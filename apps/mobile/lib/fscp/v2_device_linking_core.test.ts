import { describe, expect, it, vi } from "vitest";

import type {
  FscpV2ActivationOutcome,
  FscpV2ActivationParams,
} from "../../modules/flora_client_ffi/src/v2_activation";
import type {
  FscpV2EnrollmentOutcome,
  FscpV2EnrollmentParams,
} from "../../modules/flora_client_ffi/src/v2_enrollment";
import { FscpV2HostError } from "../../modules/flora_client_ffi/src/v2_host";
import { createV2DeviceLinking } from "./v2_device_linking_core";

const OWNER_USER_UUID = "0190aaaa-bbbb-7ccc-8ddd-eeeeeeeeeeee";
const DEVICE_UUID = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const KEY_EPOCH_ID = "11111111-2222-4333-8444-555555555555";
const UUID_V4_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

type RecordedEnrollment = Readonly<{
  ownerUserUuid: string;
  deviceUuid: string;
  signedPreKeyId: string;
  oneTimePreKeyIds: string[];
}>;

type RecordedActivation = Readonly<{
  ownerUserUuid: string;
  deviceUuid: string;
  keyEpochId: string;
}>;

class FakeV2DeviceHost {
  readonly enrollCalls: RecordedEnrollment[] = [];
  readonly activateCalls: RecordedActivation[] = [];
  enrollOutcome: FscpV2EnrollmentOutcome = { kind: "pending" };
  activateOutcome: FscpV2ActivationOutcome = { kind: "active" };

  async enrollDevice(params: FscpV2EnrollmentParams): Promise<FscpV2EnrollmentOutcome> {
    this.enrollCalls.push({
      ownerUserUuid: params.ownerUserUuid,
      deviceUuid: params.deviceUuid,
      signedPreKeyId: params.signedPreKeyId,
      oneTimePreKeyIds: [...params.oneTimePreKeyIds],
    });
    return this.enrollOutcome;
  }

  async activateDevice(params: FscpV2ActivationParams): Promise<FscpV2ActivationOutcome> {
    this.activateCalls.push({
      ownerUserUuid: params.ownerUserUuid,
      deviceUuid: params.deviceUuid,
      keyEpochId: params.keyEpochId,
    });
    return this.activateOutcome;
  }
}

describe("enrollThisDevice", () => {
  it("forwards the owner, the provider device UUID and 17 distinct UUIDv4 pre-key ids", async () => {
    const host = new FakeV2DeviceHost();
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    const outcome = await linking.enrollThisDevice(OWNER_USER_UUID);

    expect(host.enrollCalls).toHaveLength(1);
    const call = host.enrollCalls[0];
    expect(call.ownerUserUuid).toBe(OWNER_USER_UUID);
    expect(call.deviceUuid).toBe(DEVICE_UUID);
    expect(call.oneTimePreKeyIds).toHaveLength(16);

    const ids = [call.signedPreKeyId, ...call.oneTimePreKeyIds];
    ids.forEach((id) => expect(id).toMatch(UUID_V4_PATTERN));
    expect(new Set(ids).size).toBe(17);
    expect(call.oneTimePreKeyIds).not.toContain(call.signedPreKeyId);
    expect(outcome).toBe(host.enrollOutcome);
  });

  it("uses UUIDv4 ids when no pre-key generator is injected", async () => {
    const host = new FakeV2DeviceHost();
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await linking.enrollThisDevice(OWNER_USER_UUID);

    const call = host.enrollCalls[0];
    [call.signedPreKeyId, ...call.oneTimePreKeyIds].forEach((id) =>
      expect(id).toMatch(UUID_V4_PATTERN),
    );
  });

  it("uses the injected generator verbatim and in order", async () => {
    const host = new FakeV2DeviceHost();
    const sequence = [
      "signed-id",
      ...Array.from({ length: 16 }, (_, index) => `one-time-${index + 1}`),
    ];
    let cursor = 0;
    const newPreKeyId = vi.fn(() => sequence[cursor++]);

    const linking = createV2DeviceLinking(host, {
      deviceUuid: () => DEVICE_UUID,
      newPreKeyId,
    });
    await linking.enrollThisDevice(OWNER_USER_UUID);

    expect(newPreKeyId).toHaveBeenCalledTimes(17);
    const call = host.enrollCalls[0];
    expect(call.signedPreKeyId).toBe("signed-id");
    expect(call.oneTimePreKeyIds).toEqual(sequence.slice(1));
    expect([call.signedPreKeyId, ...call.oneTimePreKeyIds]).toEqual(sequence);
  });

  it("rejects a duplicate pre-key id before the host call", async () => {
    const host = new FakeV2DeviceHost();
    const linking = createV2DeviceLinking(host, {
      deviceUuid: () => DEVICE_UUID,
      newPreKeyId: () => "same-id",
    });

    await expect(linking.enrollThisDevice(OWNER_USER_UUID)).rejects.toBeInstanceOf(
      FscpV2HostError,
    );
    expect(host.enrollCalls).toHaveLength(0);
  });

  it.each(["", "   "])(
    "rejects the blank owner %j before generating or calling the host",
    async (ownerUserUuid) => {
      const host = new FakeV2DeviceHost();
      const newPreKeyId = vi.fn(() => "unused");
      const linking = createV2DeviceLinking(host, {
        deviceUuid: () => DEVICE_UUID,
        newPreKeyId,
      });

      await expect(linking.enrollThisDevice(ownerUserUuid)).rejects.toBeInstanceOf(
        FscpV2HostError,
      );
      expect(newPreKeyId).not.toHaveBeenCalled();
      expect(host.enrollCalls).toHaveLength(0);
    },
  );

  it.each(["", "   "])(
    "rejects the blank provider device UUID %j before generating or calling the host",
    async (deviceUuid) => {
      const host = new FakeV2DeviceHost();
      const newPreKeyId = vi.fn(() => "unused");
      const linking = createV2DeviceLinking(host, {
        deviceUuid: () => deviceUuid,
        newPreKeyId,
      });

      await expect(linking.enrollThisDevice(OWNER_USER_UUID)).rejects.toBeInstanceOf(
        FscpV2HostError,
      );
      expect(newPreKeyId).not.toHaveBeenCalled();
      expect(host.enrollCalls).toHaveLength(0);
    },
  );
});

describe("activateThisDevice", () => {
  it("forwards the owner, the provider device UUID and the epoch", async () => {
    const host = new FakeV2DeviceHost();
    const newPreKeyId = vi.fn(() => "unused");
    const linking = createV2DeviceLinking(host, {
      deviceUuid: () => DEVICE_UUID,
      newPreKeyId,
    });

    const outcome = await linking.activateThisDevice({
      ownerUserUuid: OWNER_USER_UUID,
      keyEpochId: KEY_EPOCH_ID,
    });

    expect(host.activateCalls).toEqual([
      {
        ownerUserUuid: OWNER_USER_UUID,
        deviceUuid: DEVICE_UUID,
        keyEpochId: KEY_EPOCH_ID,
      },
    ]);
    expect(newPreKeyId).not.toHaveBeenCalled();
    expect(outcome).toBe(host.activateOutcome);
  });

  it.each([
    ["owner", "", KEY_EPOCH_ID],
    ["epoch", OWNER_USER_UUID, ""],
    ["epoch", OWNER_USER_UUID, "   "],
  ])("rejects the blank %s (owner %j, epoch %j) before calling the host", async (
    _field,
    owner,
    epoch,
  ) => {
    const host = new FakeV2DeviceHost();
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await expect(
      linking.activateThisDevice({ ownerUserUuid: owner, keyEpochId: epoch }),
    ).rejects.toBeInstanceOf(FscpV2HostError);
    expect(host.activateCalls).toHaveLength(0);
  });

  it.each(["", "   "])(
    "rejects the blank provider device UUID %j before calling the host",
    async (deviceUuid) => {
      const host = new FakeV2DeviceHost();
      const linking = createV2DeviceLinking(host, { deviceUuid: () => deviceUuid });

      await expect(
        linking.activateThisDevice({
          ownerUserUuid: OWNER_USER_UUID,
          keyEpochId: KEY_EPOCH_ID,
        }),
      ).rejects.toBeInstanceOf(FscpV2HostError);
      expect(host.activateCalls).toHaveLength(0);
    },
  );
});

describe("error propagation", () => {
  it("propagates a provider error unchanged without calling the host", async () => {
    const host = new FakeV2DeviceHost();
    const providerError = new Error("storage read denied");
    const linking = createV2DeviceLinking(host, {
      deviceUuid: () => {
        throw providerError;
      },
    });

    await expect(linking.enrollThisDevice(OWNER_USER_UUID)).rejects.toBe(providerError);
    expect(host.enrollCalls).toHaveLength(0);
  });

  it("propagates a host error unchanged", async () => {
    const hostError = new Error("ffi command failed");
    const host = {
      enrollDevice: async (): Promise<FscpV2EnrollmentOutcome> => {
        throw hostError;
      },
      activateDevice: async (): Promise<FscpV2ActivationOutcome> => ({ kind: "active" }),
    };
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await expect(linking.enrollThisDevice(OWNER_USER_UUID)).rejects.toBe(hostError);
  });
});

describe("outcome forwarding", () => {
  it("returns the pending enrollment outcome unchanged", async () => {
    const host = new FakeV2DeviceHost();
    const pending: FscpV2EnrollmentOutcome = { kind: "pending" };
    host.enrollOutcome = pending;
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await expect(linking.enrollThisDevice(OWNER_USER_UUID)).resolves.toBe(pending);
  });

  it("returns the active activation outcome unchanged", async () => {
    const host = new FakeV2DeviceHost();
    const active: FscpV2ActivationOutcome = { kind: "active" };
    host.activateOutcome = active;
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await expect(
      linking.activateThisDevice({
        ownerUserUuid: OWNER_USER_UUID,
        keyEpochId: KEY_EPOCH_ID,
      }),
    ).resolves.toBe(active);
  });

  it("returns the not-approved activation outcome unchanged", async () => {
    const host = new FakeV2DeviceHost();
    const notApproved: FscpV2ActivationOutcome = { kind: "not-approved" };
    host.activateOutcome = notApproved;
    const linking = createV2DeviceLinking(host, { deviceUuid: () => DEVICE_UUID });

    await expect(
      linking.activateThisDevice({
        ownerUserUuid: OWNER_USER_UUID,
        keyEpochId: KEY_EPOCH_ID,
      }),
    ).resolves.toBe(notApproved);
  });
});
