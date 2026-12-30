import { describe, expect, it } from "vitest";

import {
  FFI_STATUS,
  type FscpV2ApplyD2dEnvelopeRequest,
  type FscpV2D2dAppliedDto,
} from "../../modules/flora_client_ffi/src/bridge";
import { FscpV2BridgeError } from "../../modules/flora_client_ffi/src/v2";
import type { FscpV2Commands } from "../../modules/flora_client_ffi/src/v2";
import { FscpV2HostError } from "../../modules/flora_client_ffi/src/v2_host";
import type { V2DeviceBundleRead, V2RecoveryEnvelopeRead } from "./v2_recovery_api";
import {
  V2_DEVICE_RECOVERY_CODES,
  createV2DeviceRecovery,
  type V2DeviceRecoveryApi,
  type V2DeviceRecoveryParams,
} from "./v2_device_recovery";

const OWNER_USER_UUID = "owner-1";
const KEY_EPOCH_ID = "epoch-1";
const DEVICE_UUID = "device-1";
const SOURCE_DEVICE_UUID = "source-device-1";
const RECOVERY_REQUEST_ID = "recovery-request-1";
const EXPIRES_AT_UNIX_SECONDS = 1_796_552_430;

const ENVELOPE: Record<string, unknown> = {
  version: 2,
  recoveryRequestId: RECOVERY_REQUEST_ID,
  userUuid: OWNER_USER_UUID,
  targetDeviceUuid: DEVICE_UUID,
  sourceDeviceUuid: SOURCE_DEVICE_UUID,
};

const SOURCE_BUNDLE: Record<string, unknown> = {
  bundleRevision: 2,
  deviceKeyId: "source-device-key",
  deviceUuid: SOURCE_DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  userUuid: OWNER_USER_UUID,
  version: 2,
};

const PARAMS: V2DeviceRecoveryParams = {
  ownerUserUuid: OWNER_USER_UUID,
  keyEpochId: KEY_EPOCH_ID,
  deviceUuid: DEVICE_UUID,
};

const ENVELOPE_READ: V2RecoveryEnvelopeRead = {
  ok: true,
  found: true,
  envelope: ENVELOPE,
  sourceDeviceUuid: SOURCE_DEVICE_UUID,
  recoveryRequestId: RECOVERY_REQUEST_ID,
  createdAt: "2026-12-06T10:20:29.999Z",
  expiresAt: "2026-12-06T10:20:30.999Z",
  expiresAtUnixSeconds: EXPIRES_AT_UNIX_SECONDS,
};

const ACTIVE_BUNDLE_READ: V2DeviceBundleRead = {
  ok: true,
  found: true,
  status: "active",
  bundle: SOURCE_BUNDLE,
};

const APPLIED: FscpV2D2dAppliedDto = {
  requestId: 7,
  recoveryRequestId: RECOVERY_REQUEST_ID,
  epochsApplied: 3,
};

type ApiCall = Readonly<{ keyEpochId: string; deviceUuid: string }>;
type FakeApiCalls = { envelope: ApiCall[]; bundle: ApiCall[] };

function fakeApi(
  envelope: V2RecoveryEnvelopeRead,
  bundle: V2DeviceBundleRead = { ok: true, found: false },
): { api: V2DeviceRecoveryApi; calls: FakeApiCalls } {
  const calls: FakeApiCalls = { envelope: [], bundle: [] };
  const api: V2DeviceRecoveryApi = {
    getRecoveryEnvelope: async (params) => {
      calls.envelope.push({ keyEpochId: params.keyEpochId, deviceUuid: params.deviceUuid });
      return envelope;
    },
    getDeviceBundle: async (params) => {
      calls.bundle.push({ keyEpochId: params.keyEpochId, deviceUuid: params.deviceUuid });
      return bundle;
    },
  };
  return { api, calls };
}

function fakeCommands(
  applied: FscpV2D2dAppliedDto = APPLIED,
  impl?: (request: FscpV2ApplyD2dEnvelopeRequest) => Promise<FscpV2D2dAppliedDto>,
): { commands: Pick<FscpV2Commands, "applyD2dEnvelope">; calls: FscpV2ApplyD2dEnvelopeRequest[] } {
  const calls: FscpV2ApplyD2dEnvelopeRequest[] = [];
  const commands: Pick<FscpV2Commands, "applyD2dEnvelope"> = {
    applyD2dEnvelope: async (request) => {
      calls.push(request);
      return impl === undefined ? applied : impl(request);
    },
  };
  return { commands, calls };
}

describe("createV2DeviceRecovery", () => {
  it("waits when the target device has no stored recovery envelope yet", async () => {
    const { api, calls } = fakeApi({ ok: true, found: false });
    const { commands, calls: applyCalls } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).resolves.toEqual({ kind: "waiting" });

    expect(calls.envelope).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: DEVICE_UUID },
    ]);
    expect(calls.bundle).toEqual([]);
    expect(applyCalls).toEqual([]);
  });

  it.each([
    [
      "HTTP failure",
      { ok: false, status: 503, code: "messaging.e2e.unavailable" } as const,
      503,
      "messaging.e2e.unavailable",
    ],
    ["malformed body", { ok: false, status: 200, code: "malformed" } as const, 200, "malformed"],
  ])("rejects at the envelope stage on %s without a source read", async (_label, read, status, code) => {
    const { api, calls } = fakeApi(read);
    const { commands, calls: applyCalls } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "envelope",
      status,
      code,
    });

    expect(calls.envelope).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: DEVICE_UUID },
    ]);
    expect(calls.bundle).toEqual([]);
    expect(applyCalls).toEqual([]);
  });

  it("rejects at the source stage when the source bundle read fails", async () => {
    const { api, calls } = fakeApi(ENVELOPE_READ, {
      ok: false,
      status: 403,
      code: "messaging.e2e.forbidden",
    });
    const { commands, calls: applyCalls } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "source",
      status: 403,
      code: "messaging.e2e.forbidden",
    });

    expect(calls.envelope).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: DEVICE_UUID },
    ]);
    expect(calls.bundle).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: SOURCE_DEVICE_UUID },
    ]);
    expect(applyCalls).toEqual([]);
  });

  it("rejects at the source stage when the source bundle is absent", async () => {
    const { api } = fakeApi(ENVELOPE_READ, { ok: true, found: false });
    const { commands, calls: applyCalls } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "source",
      status: 404,
      code: V2_DEVICE_RECOVERY_CODES.sourceNotFound,
    });
    expect(V2_DEVICE_RECOVERY_CODES.sourceNotFound).toBe("source_not_found");
    expect(applyCalls).toEqual([]);
  });

  it.each(["pending", "revoked"] as const)(
    "rejects at the source stage when the source bundle is %s without calling apply",
    async (sourceStatus) => {
      const { api } = fakeApi(ENVELOPE_READ, {
        ok: true,
        found: true,
        status: sourceStatus,
        bundle: SOURCE_BUNDLE,
      });
      const { commands, calls: applyCalls } = fakeCommands();
      const recovery = createV2DeviceRecovery(commands, api);

      await expect(recovery.recover(PARAMS)).resolves.toEqual({
        kind: "rejected",
        stage: "source",
        status: 0,
        code: V2_DEVICE_RECOVERY_CODES.sourceNotActive,
      });
      expect(V2_DEVICE_RECOVERY_CODES.sourceNotActive).toBe("source_not_active");
      expect(applyCalls).toEqual([]);
    },
  );

  it("applies the exact envelope and verified active source bundle in one command", async () => {
    const { api, calls } = fakeApi(ENVELOPE_READ, ACTIVE_BUNDLE_READ);
    const { commands, calls: applyCalls } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).resolves.toEqual({
      kind: "applied",
      recoveryRequestId: RECOVERY_REQUEST_ID,
      epochsApplied: 3,
    });

    expect(calls.envelope).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: DEVICE_UUID },
    ]);
    expect(calls.bundle).toEqual([
      { keyEpochId: KEY_EPOCH_ID, deviceUuid: SOURCE_DEVICE_UUID },
    ]);
    expect(applyCalls).toEqual([
      {
        ownerUserUuid: OWNER_USER_UUID,
        recoveryRequestId: RECOVERY_REQUEST_ID,
        sourceDeviceUuid: SOURCE_DEVICE_UUID,
        expiresAtUnixSeconds: EXPIRES_AT_UNIX_SECONDS,
        envelope: ENVELOPE,
        sourceBundle: SOURCE_BUNDLE,
      },
    ]);
    expect(applyCalls[0]?.envelope).toBe(ENVELOPE);
    expect(applyCalls[0]?.sourceBundle).toBe(SOURCE_BUNDLE);
    expect(Object.keys(applyCalls[0] ?? {})).toHaveLength(6);
  });

  it("forwards padded ids unchanged once they pass the non-blank validation", async () => {
    const { api, calls } = fakeApi(ENVELOPE_READ, ACTIVE_BUNDLE_READ);
    const { commands } = fakeCommands();
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(
      recovery.recover({
        ownerUserUuid: ` ${OWNER_USER_UUID} `,
        keyEpochId: ` ${KEY_EPOCH_ID} `,
        deviceUuid: ` ${DEVICE_UUID} `,
      }),
    ).resolves.toEqual({
      kind: "applied",
      recoveryRequestId: RECOVERY_REQUEST_ID,
      epochsApplied: 3,
    });

    expect(calls.envelope).toEqual([
      { keyEpochId: ` ${KEY_EPOCH_ID} `, deviceUuid: ` ${DEVICE_UUID} ` },
    ]);
  });

  it("rejects blank params before any HTTP or command call", async () => {
    const invalid: readonly V2DeviceRecoveryParams[] = [
      { ...PARAMS, ownerUserUuid: "" },
      { ...PARAMS, ownerUserUuid: "   " },
      { ...PARAMS, keyEpochId: "" },
      { ...PARAMS, keyEpochId: "\t\n" },
      { ...PARAMS, deviceUuid: "" },
      { ...PARAMS, deviceUuid: "  " },
    ];

    for (const params of invalid) {
      const { api, calls } = fakeApi(ENVELOPE_READ, ACTIVE_BUNDLE_READ);
      const { commands, calls: applyCalls } = fakeCommands();
      const recovery = createV2DeviceRecovery(commands, api);

      const error = await recovery.recover(params).catch((value: unknown) => value);

      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      expect(calls.envelope).toEqual([]);
      expect(calls.bundle).toEqual([]);
      expect(applyCalls).toEqual([]);
    }
  });

  it("propagates an FFI command failure unchanged", async () => {
    const failure = new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: d2d apply was rejected",
      { ffiStatus: FFI_STATUS.fscpError, errorCode: FFI_STATUS.fscpError },
    );
    const { api } = fakeApi(ENVELOPE_READ, ACTIVE_BUNDLE_READ);
    const { commands, calls: applyCalls } = fakeCommands(undefined, () => Promise.reject(failure));
    const recovery = createV2DeviceRecovery(commands, api);

    await expect(recovery.recover(PARAMS)).rejects.toBe(failure);
    expect(applyCalls).toHaveLength(1);
  });

  it("propagates a transport failure from either HTTP read unchanged", async () => {
    const envelopeFailure = new TypeError("network down on envelope");
    const bundleFailure = new TypeError("network down on bundle");

    const envelopeApi: V2DeviceRecoveryApi = {
      getRecoveryEnvelope: async () => {
        throw envelopeFailure;
      },
      getDeviceBundle: async () => ACTIVE_BUNDLE_READ,
    };
    const { commands, calls: applyCalls } = fakeCommands();
    await expect(createV2DeviceRecovery(commands, envelopeApi).recover(PARAMS)).rejects.toBe(
      envelopeFailure,
    );
    expect(applyCalls).toEqual([]);

    const bundleApi: V2DeviceRecoveryApi = {
      getRecoveryEnvelope: async () => ENVELOPE_READ,
      getDeviceBundle: async () => {
        throw bundleFailure;
      },
    };
    await expect(createV2DeviceRecovery(commands, bundleApi).recover(PARAMS)).rejects.toBe(
      bundleFailure,
    );
    expect(applyCalls).toEqual([]);
  });
});
