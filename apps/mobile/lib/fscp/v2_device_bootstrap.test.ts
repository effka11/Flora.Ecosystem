import { beforeEach, describe, expect, it, vi } from "vitest";

import type {
  FscpV2BootstrapEpochRequest,
  FscpV2BootstrapEpochWithPasswordRequest,
  FscpV2BootstrapOutcomeDto,
} from "../../modules/flora_client_ffi/src/bridge";
import {
  bootstrapV2DeviceForOwner,
  type V2DeviceBootstrapResult,
} from "./v2_device_bootstrap";

const mocks = vi.hoisted(() => ({
  createFscpV2Commands: vi.fn(),
  storedDeviceUuid: vi.fn(() => "stored-device-uuid"),
}));

vi.mock("flora-client-ffi", () => ({
  createFscpV2Commands: mocks.createFscpV2Commands,
  floraClientFfi: {},
}));

vi.mock("./v2_device_identity", () => ({
  getOrCreateStoredV2DeviceUuid: mocks.storedDeviceUuid,
}));

const OWNER_USER_UUID = "0190aaaa-bbbb-7ccc-8ddd-eeeeeeeeeeee";
const DEVICE_UUID = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const EPOCH_ID = "11111111-2222-4333-8444-555555555555";
const TIMESTAMP = "2026-12-17T10:00:00.000Z";

const UUID_V4_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

function outcome(overrides: Partial<FscpV2BootstrapOutcomeDto> = {}): FscpV2BootstrapOutcomeDto {
  return {
    requestId: 1,
    ownerUserUuid: OWNER_USER_UUID,
    status: "bootstrapped",
    newKeyEpochId: EPOCH_ID,
    code: null,
    ...overrides,
  };
}

function sequenceUuid(prefix: string): () => string {
  let next = 0;
  return () => {
    next += 1;
    return `${prefix}-${next}`;
  };
}

function fakeCommands(
  respond: (request: FscpV2BootstrapEpochRequest) => Promise<FscpV2BootstrapOutcomeDto>,
): { bootstrapEpoch: ReturnType<typeof vi.fn>; requests: FscpV2BootstrapEpochRequest[] } {
  const requests: FscpV2BootstrapEpochRequest[] = [];
  const bootstrapEpoch = vi.fn(async (request: FscpV2BootstrapEpochRequest) => {
    requests.push(request);
    return respond(request);
  });
  return { bootstrapEpoch, requests };
}

beforeEach(() => {
  mocks.storedDeviceUuid.mockClear();
  mocks.createFscpV2Commands.mockReset();
});

describe("bootstrapV2DeviceForOwner", () => {
  it("builds the exact genesis request and maps a bootstrapped outcome", async () => {
    const commands = fakeCommands(async () => outcome());
    const newUuid = sequenceUuid("id");

    const result = await bootstrapV2DeviceForOwner(`  ${OWNER_USER_UUID}  `, {
      commands,
      deviceUuid: () => `  ${DEVICE_UUID}  `,
      newUuid,
      nowIso: () => TIMESTAMP,
    });

    expect(result).toEqual<V2DeviceBootstrapResult>({
      kind: "bootstrapped",
      newKeyEpochId: EPOCH_ID,
    });
    expect(commands.requests).toHaveLength(1);
    const request = commands.requests[0]!;
    expect(Object.keys(request).sort()).toEqual([
      "backupKeyId",
      "createdAt",
      "deviceUuid",
      "idempotencyKey",
      "newKeyEpochId",
      "oneTimePreKeyIds",
      "ownerUserUuid",
      "signedPreKeyId",
      "updatedAt",
      "uxConfirmationId",
    ]);
    expect(request.ownerUserUuid).toBe(OWNER_USER_UUID);
    expect(request.deviceUuid).toBe(DEVICE_UUID);
    expect(request.createdAt).toBe(TIMESTAMP);
    expect(request.updatedAt).toBe(TIMESTAMP);
    expect(request.newKeyEpochId).toBe("id-18");
    expect(request.idempotencyKey).toBe("id-19");
    expect(request.uxConfirmationId).toBe("id-20");
    expect(request.backupKeyId).toBe("id-21");
    expect(request.signedPreKeyId).toBe("id-1");
    expect(request.oneTimePreKeyIds).toHaveLength(16);
    expect(request.oneTimePreKeyIds[0]).toBe("id-2");
    expect(request.oneTimePreKeyIds[15]).toBe("id-17");
    const preKeys = [request.signedPreKeyId, ...request.oneTimePreKeyIds];
    expect(new Set(preKeys).size).toBe(17);
  });

  it("maps a rejected outcome to its closed refusal code", async () => {
    const commands = fakeCommands(async () =>
      outcome({ status: "rejected", newKeyEpochId: null, code: "stepUpRequired" }),
    );

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "rejected", code: "stepUpRequired" });
  });

  it("maps a rejected outcome without a code to unknown", async () => {
    const commands = fakeCommands(async () =>
      outcome({ status: "rejected", newKeyEpochId: null, code: null }),
    );

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "rejected", code: "unknown" });
  });

  it("maps a malformed bootstrapped outcome to failed", async () => {
    const commands = fakeCommands(async () => outcome({ newKeyEpochId: null }));

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "failed", code: null });
  });

  it("maps a throwing command to failed without leaking details", async () => {
    const commands = fakeCommands(async () => {
      throw new Error("native bootstrap failed");
    });

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "failed", code: null });
  });

  it("fails params on a blank owner without calling the command", async () => {
    const commands = fakeCommands(async () => outcome());

    await expect(
      bootstrapV2DeviceForOwner("   ", {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "failed", code: "params" });
    expect(commands.bootstrapEpoch).not.toHaveBeenCalled();
  });

  it("fails params when the generator repeats a pre-key id", async () => {
    const commands = fakeCommands(async () => outcome());

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: () => "same-id",
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "failed", code: "params" });
    expect(commands.bootstrapEpoch).not.toHaveBeenCalled();
  });

  it("fails params when generating ids throws", async () => {
    const commands = fakeCommands(async () => outcome());

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: () => {
          throw new Error("entropy");
        },
        nowIso: () => TIMESTAMP,
      }),
    ).resolves.toEqual({ kind: "failed", code: null });
  });

  it("uses the stored device uuid, UUIDv4 defaults and one lazy commands singleton", async () => {
    const requests: FscpV2BootstrapEpochRequest[] = [];
    const defaultCommands = {
      bootstrapEpoch: vi.fn(async (request: FscpV2BootstrapEpochRequest) => {
        requests.push(request);
        return outcome({ ownerUserUuid: request.ownerUserUuid });
      }),
    };
    mocks.createFscpV2Commands.mockReturnValue(defaultCommands);

    const first = await bootstrapV2DeviceForOwner(OWNER_USER_UUID);
    const second = await bootstrapV2DeviceForOwner(OWNER_USER_UUID);

    expect(first).toEqual({ kind: "bootstrapped", newKeyEpochId: EPOCH_ID });
    expect(second).toEqual({ kind: "bootstrapped", newKeyEpochId: EPOCH_ID });
    expect(mocks.createFscpV2Commands).toHaveBeenCalledTimes(1);
    expect(defaultCommands.bootstrapEpoch).toHaveBeenCalledTimes(2);
    expect(mocks.storedDeviceUuid).toHaveBeenCalledTimes(2);

    const request = requests[0]!;
    expect(request.ownerUserUuid).toBe(OWNER_USER_UUID);
    expect(request.deviceUuid).toBe("stored-device-uuid");
    expect(request.newKeyEpochId).toMatch(UUID_V4_PATTERN);
    expect(request.idempotencyKey).toMatch(UUID_V4_PATTERN);
    expect(request.uxConfirmationId).toMatch(UUID_V4_PATTERN);
    expect(request.backupKeyId).toMatch(UUID_V4_PATTERN);
    expect(request.signedPreKeyId).toMatch(UUID_V4_PATTERN);
    expect(request.oneTimePreKeyIds).toHaveLength(16);
    for (const id of request.oneTimePreKeyIds) {
      expect(id).toMatch(UUID_V4_PATTERN);
    }
    const uniqueIds = new Set([
      request.signedPreKeyId,
      ...request.oneTimePreKeyIds,
      request.newKeyEpochId,
      request.idempotencyKey,
      request.uxConfirmationId,
      request.backupKeyId,
    ]);
    expect(uniqueIds.size).toBe(21);
    expect(new Date(request.createdAt).toISOString()).toBe(request.createdAt);
    expect(request.updatedAt).toBe(request.createdAt);
  });

  it("seals the first backup with the account password when one is supplied", async () => {
    const requests: FscpV2BootstrapEpochWithPasswordRequest[] = [];
    const bootstrapEpochWithPassword = vi.fn(
      async (request: FscpV2BootstrapEpochWithPasswordRequest) => {
        requests.push(request);
        return outcome({ ownerUserUuid: request.ownerUserUuid });
      },
    );
    const bootstrapEpoch = vi.fn(async () => outcome());
    const commands = { bootstrapEpoch, bootstrapEpochWithPassword };

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
        accountPassword: "  account password  ",
      }),
    ).resolves.toEqual({ kind: "bootstrapped", newKeyEpochId: EPOCH_ID });

    expect(bootstrapEpoch).not.toHaveBeenCalled();
    expect(bootstrapEpochWithPassword).toHaveBeenCalledTimes(1);
    const request = requests[0]!;
    expect(Object.keys(request).sort()).toEqual([
      "accountPassword",
      "accountRecoverySessionId",
      "accountState",
      "backupKeyId",
      "createdAt",
      "deviceUuid",
      "idempotencyKey",
      "newKeyEpochId",
      "oneTimePreKeyIds",
      "ownerUserUuid",
      "signedPreKeyId",
      "updatedAt",
      "uxConfirmationId",
    ]);
    expect(request.ownerUserUuid).toBe(OWNER_USER_UUID);
    expect(request.deviceUuid).toBe(DEVICE_UUID);
    expect(request.createdAt).toBe(TIMESTAMP);
    expect(request.updatedAt).toBe(TIMESTAMP);
    expect(request.accountPassword).toBe("  account password  ");
    expect(request.accountState).toBe("notInitialized");
    expect(request.accountRecoverySessionId).toBeNull();
  });

  it("passes a locked account state with the trimmed recovery session", async () => {
    const requests: FscpV2BootstrapEpochWithPasswordRequest[] = [];
    const commands = {
      bootstrapEpoch: vi.fn(async () => outcome()),
      bootstrapEpochWithPassword: vi.fn(
        async (request: FscpV2BootstrapEpochWithPasswordRequest) => {
          requests.push(request);
          return outcome({ ownerUserUuid: request.ownerUserUuid });
        },
      ),
    };

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
        accountPassword: "account-password",
        accountState: "locked",
        accountRecoverySessionId: "  recovery-session  ",
      }),
    ).resolves.toEqual({ kind: "bootstrapped", newKeyEpochId: EPOCH_ID });

    expect(requests[0]?.accountState).toBe("locked");
    expect(requests[0]?.accountRecoverySessionId).toBe("recovery-session");
  });

  it("fails params when locked or activeNewEpoch has no recovery session", async () => {
    for (const accountState of ["locked", "activeNewEpoch"] as const) {
      const commands = {
        bootstrapEpoch: vi.fn(async () => outcome()),
        bootstrapEpochWithPassword: vi.fn(async () => outcome()),
      };

      await expect(
        bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
          commands,
          deviceUuid: () => DEVICE_UUID,
          newUuid: sequenceUuid("id"),
          nowIso: () => TIMESTAMP,
          accountPassword: "account-password",
          accountState,
        }),
      ).resolves.toEqual({ kind: "failed", code: "params" });
      expect(commands.bootstrapEpochWithPassword).not.toHaveBeenCalled();
      expect(commands.bootstrapEpoch).not.toHaveBeenCalled();
    }
  });

  it("fails when the password-bound command is unavailable", async () => {
    const commands = { bootstrapEpoch: vi.fn(async () => outcome()) };

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
        accountPassword: "account-password",
      }),
    ).resolves.toEqual({ kind: "failed", code: null });
    expect(commands.bootstrapEpoch).not.toHaveBeenCalled();
  });

  it("falls back to the random-passphrase bootstrap for a blank account password", async () => {
    const bootstrapEpochWithPassword = vi.fn(async () => outcome());
    const commands = {
      bootstrapEpoch: vi.fn(async () => outcome()),
      bootstrapEpochWithPassword,
    };

    await expect(
      bootstrapV2DeviceForOwner(OWNER_USER_UUID, {
        commands,
        deviceUuid: () => DEVICE_UUID,
        newUuid: sequenceUuid("id"),
        nowIso: () => TIMESTAMP,
        accountPassword: "   ",
      }),
    ).resolves.toEqual({ kind: "bootstrapped", newKeyEpochId: EPOCH_ID });
    expect(commands.bootstrapEpoch).toHaveBeenCalledTimes(1);
    expect(bootstrapEpochWithPassword).not.toHaveBeenCalled();
  });
});
