import { describe, expect, it, vi } from "vitest";

import type { FscpV2DeviceBundlesDto } from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import {
  activeDeviceUuidFromBundles,
  createV2Runtime,
  isThreadLocked,
  resolveActiveDeviceUuid,
  type V2RuntimeDeps,
} from "./v2_runtime";

const OWNER_USER_UUID = "owner-1";
const DEVICE_UUID = "device-1";

type FakeHost = {
  host: FscpV2Host;
  forgetSessions: ReturnType<typeof vi.fn<(ownerUserUuid?: string) => void>>;
};

function makeHost(): FakeHost {
  const forgetSessions = vi.fn<(ownerUserUuid?: string) => void>();
  const unused = async (): Promise<never> => {
    throw new Error("the runtime test host must not be called past forgetSessions");
  };
  const host: FscpV2Host = {
    ensureMaterial: unused,
    sendText: unused,
    receiveDm: unused,
    receiveDmPreview: unused,
    deviceBundles: unused,
    safetyNumber: unused,
    sendRetry: unused,
    signDeviceApproval: unused,
    signDeviceProof: unused,
    applyD2dEnvelope: unused,
    restoreKeyBackup: unused,
    rotateKeyBackupPassphrase: unused,
    forgetSessions,
  };
  return { forgetSessions, host };
}

function makeDeps(overrides: Partial<V2RuntimeDeps> = {}) {
  const { forgetSessions, host } = makeHost();
  const handshake = vi.fn();
  const createHost = vi.fn(() => host);
  const isAvailable = vi.fn(() => true);
  const deps: V2RuntimeDeps = { isAvailable, handshake, createHost, ...overrides };
  return { createHost, deps, forgetSessions, handshake, host, isAvailable };
}

function bundlesWith(activeBundle: Record<string, unknown>): FscpV2DeviceBundlesDto {
  return { requestId: 1, pendingBundle: {}, activeBundle };
}

describe("createV2Runtime", () => {
  it("does not start and calls neither handshake nor createHost when the module is unavailable", () => {
    const { createHost, deps, handshake } = makeDeps({ isAvailable: () => false });
    const runtime = createV2Runtime(deps);

    expect(runtime.ensureStarted()).toBe(false);
    expect(runtime.host()).toBeNull();
    expect(handshake).not.toHaveBeenCalled();
    expect(createHost).not.toHaveBeenCalled();
  });

  it("reports availability from deps without starting the runtime", () => {
    const ready = makeDeps();
    const readyRuntime = createV2Runtime(ready.deps);
    expect(readyRuntime.available()).toBe(true);
    expect(ready.handshake).not.toHaveBeenCalled();
    expect(ready.createHost).not.toHaveBeenCalled();

    const missing = makeDeps({ isAvailable: () => false });
    const missingRuntime = createV2Runtime(missing.deps);
    expect(missingRuntime.available()).toBe(false);
    expect(missing.handshake).not.toHaveBeenCalled();
    expect(missing.createHost).not.toHaveBeenCalled();
  });

  it("reports unavailable and never throws when isAvailable throws", () => {
    const { createHost, deps, handshake } = makeDeps({
      isAvailable: () => {
        throw new Error("bridge probe failed");
      },
    });
    const runtime = createV2Runtime(deps);

    expect(runtime.available()).toBe(false);
    expect(handshake).not.toHaveBeenCalled();
    expect(createHost).not.toHaveBeenCalled();
  });

  it("does not mark the runtime started when available() is called", () => {
    const { createHost, deps, handshake } = makeDeps();
    const runtime = createV2Runtime(deps);

    expect(runtime.available()).toBe(true);
    expect(runtime.host()).not.toBeNull();
    expect(handshake).toHaveBeenCalledTimes(1);
    expect(createHost).toHaveBeenCalledTimes(1);
  });

  it("returns false and keeps no host when the handshake throws", () => {
    const { createHost, deps } = makeDeps({
      handshake: () => {
        throw new Error("bridge is not ready");
      },
    });
    const runtime = createV2Runtime(deps);

    expect(runtime.ensureStarted()).toBe(false);
    expect(runtime.host()).toBeNull();
    expect(createHost).not.toHaveBeenCalled();
  });

  it("returns false and keeps no host when createHost throws", () => {
    const { deps, handshake } = makeDeps({
      createHost: () => {
        throw new Error("commands refused");
      },
    });
    const runtime = createV2Runtime(deps);

    expect(runtime.ensureStarted()).toBe(false);
    expect(runtime.host()).toBeNull();
    expect(handshake).toHaveBeenCalled();
  });

  it("retries a failed start on the next call", () => {
    const { host } = makeHost();
    const handshake = vi
      .fn()
      .mockImplementationOnce(() => {
        throw new Error("bridge is not ready");
      })
      .mockImplementation(() => {});
    const createHost = vi.fn(() => host);
    const runtime = createV2Runtime({ isAvailable: () => true, handshake, createHost });

    expect(runtime.ensureStarted()).toBe(false);
    expect(runtime.ensureStarted()).toBe(true);
    expect(runtime.host()).toBe(host);
    expect(handshake).toHaveBeenCalledTimes(2);
    expect(createHost).toHaveBeenCalledTimes(1);
  });

  it("starts exactly once across repeated ensureStarted calls", () => {
    const { createHost, deps, handshake, host } = makeDeps();
    const runtime = createV2Runtime(deps);

    expect(runtime.ensureStarted()).toBe(true);
    expect(runtime.ensureStarted()).toBe(true);
    expect(runtime.host()).toBe(host);
    expect(handshake).toHaveBeenCalledTimes(1);
    expect(createHost).toHaveBeenCalledTimes(1);
  });

  it("auto-starts from host() and returns the same host on later calls", () => {
    const { createHost, deps, handshake, host } = makeDeps();
    const runtime = createV2Runtime(deps);

    expect(runtime.host()).toBe(host);
    expect(handshake).toHaveBeenCalledTimes(1);
    expect(createHost).toHaveBeenCalledTimes(1);
    expect(runtime.host()).toBe(host);
    expect(handshake).toHaveBeenCalledTimes(1);
  });

  it("delegates forgetSessions to the running host", () => {
    const { deps, forgetSessions } = makeDeps();
    const runtime = createV2Runtime(deps);
    expect(runtime.ensureStarted()).toBe(true);

    runtime.forgetSessions(OWNER_USER_UUID);
    expect(forgetSessions).toHaveBeenCalledTimes(1);
    expect(forgetSessions).toHaveBeenLastCalledWith(OWNER_USER_UUID);

    runtime.forgetSessions();
    expect(forgetSessions).toHaveBeenCalledTimes(2);
    expect(forgetSessions).toHaveBeenLastCalledWith(undefined);
  });

  it("does nothing in forgetSessions before the runtime starts", () => {
    const { createHost, deps, forgetSessions, handshake } = makeDeps();
    const runtime = createV2Runtime(deps);

    runtime.forgetSessions(OWNER_USER_UUID);

    expect(forgetSessions).not.toHaveBeenCalled();
    expect(handshake).not.toHaveBeenCalled();
    expect(createHost).not.toHaveBeenCalled();
  });
});

describe("activeDeviceUuidFromBundles", () => {
  it("returns the trimmed device uuid of the active bundle", () => {
    expect(activeDeviceUuidFromBundles(bundlesWith({ deviceUuid: `  ${DEVICE_UUID}\n` }))).toBe(
      DEVICE_UUID,
    );
  });

  it("returns the device uuid unchanged when there is nothing to trim", () => {
    expect(activeDeviceUuidFromBundles(bundlesWith({ deviceUuid: DEVICE_UUID }))).toBe(DEVICE_UUID);
  });

  it("reads only the active bundle", () => {
    const bundles: FscpV2DeviceBundlesDto = {
      requestId: 2,
      pendingBundle: { deviceUuid: "pending-device" },
      activeBundle: {},
    };

    expect(activeDeviceUuidFromBundles(bundles)).toBeNull();
  });

  it("returns null for a blank device uuid", () => {
    expect(activeDeviceUuidFromBundles(bundlesWith({ deviceUuid: " \t\n " }))).toBeNull();
  });

  it("returns null when the active bundle has no device uuid", () => {
    expect(activeDeviceUuidFromBundles(bundlesWith({}))).toBeNull();
  });

  it("returns null for a non-string device uuid", () => {
    expect(activeDeviceUuidFromBundles(bundlesWith({ deviceUuid: 42 }))).toBeNull();
    expect(activeDeviceUuidFromBundles(bundlesWith({ deviceUuid: null }))).toBeNull();
  });
});

type DeviceBundlesFn = (ownerUserUuid: string) => Promise<FscpV2DeviceBundlesDto>;

describe("resolveActiveDeviceUuid", () => {
  it("reads the active bundle of the trimmed owner through the host", async () => {
    const deviceBundles = vi.fn<DeviceBundlesFn>(async () =>
      bundlesWith({ deviceUuid: DEVICE_UUID }),
    );
    const host = vi.fn(() => ({ deviceBundles }));

    await expect(
      resolveActiveDeviceUuid({ ownerUserUuid: `  ${OWNER_USER_UUID} `, host }),
    ).resolves.toBe(DEVICE_UUID);
    expect(host).toHaveBeenCalledTimes(1);
    expect(deviceBundles).toHaveBeenCalledTimes(1);
    expect(deviceBundles).toHaveBeenCalledWith(OWNER_USER_UUID);
  });

  it("returns null without touching the host for a blank or missing owner", async () => {
    const host = vi.fn(() => null);

    for (const ownerUserUuid of ["  ", null, undefined]) {
      await expect(resolveActiveDeviceUuid({ ownerUserUuid, host })).resolves.toBeNull();
    }
    expect(host).not.toHaveBeenCalled();
  });

  it("returns null when the host is unavailable", async () => {
    await expect(
      resolveActiveDeviceUuid({ ownerUserUuid: OWNER_USER_UUID, host: () => null }),
    ).resolves.toBeNull();
  });

  it("returns null when reading the host throws", async () => {
    const host = vi.fn((): { deviceBundles: DeviceBundlesFn } | null => {
      throw new Error("bridge failed");
    });

    await expect(
      resolveActiveDeviceUuid({ ownerUserUuid: OWNER_USER_UUID, host }),
    ).resolves.toBeNull();
    expect(host).toHaveBeenCalledTimes(1);
  });

  it("returns null when deviceBundles rejects", async () => {
    const deviceBundles = vi.fn<DeviceBundlesFn>(async () => {
      throw new Error("material missing");
    });

    await expect(
      resolveActiveDeviceUuid({
        ownerUserUuid: OWNER_USER_UUID,
        host: () => ({ deviceBundles }),
      }),
    ).resolves.toBeNull();
    expect(deviceBundles).toHaveBeenCalledTimes(1);
  });

  it("returns null when the active bundle has no usable device uuid", async () => {
    const deviceBundles = vi.fn<DeviceBundlesFn>(async () => bundlesWith({}));

    await expect(
      resolveActiveDeviceUuid({
        ownerUserUuid: OWNER_USER_UUID,
        host: () => ({ deviceBundles }),
      }),
    ).resolves.toBeNull();
  });
});

describe("isThreadLocked", () => {
  it("keeps a v1-ready thread unblocked for DMs and groups", () => {
    expect(
      isThreadLocked({ fscpReady: true, isGroupChat: false, v2DmActiveDeviceUuid: null }),
    ).toBe(false);
    expect(
      isThreadLocked({ fscpReady: true, isGroupChat: true, v2DmActiveDeviceUuid: null }),
    ).toBe(false);
  });

  it("unblocks a DM with active v2 material even without v1 readiness", () => {
    expect(
      isThreadLocked({
        fscpReady: false,
        isGroupChat: false,
        v2DmActiveDeviceUuid: DEVICE_UUID,
      }),
    ).toBe(false);
  });

  it("blocks a DM without v1 readiness or a usable v2 active device", () => {
    expect(
      isThreadLocked({ fscpReady: false, isGroupChat: false, v2DmActiveDeviceUuid: null }),
    ).toBe(true);
    expect(
      isThreadLocked({ fscpReady: false, isGroupChat: false, v2DmActiveDeviceUuid: " \t " }),
    ).toBe(true);
  });

  it("keeps group chats requiring v1 readiness even with a v2 device", () => {
    expect(
      isThreadLocked({
        fscpReady: false,
        isGroupChat: true,
        v2DmActiveDeviceUuid: DEVICE_UUID,
      }),
    ).toBe(true);
  });
});
