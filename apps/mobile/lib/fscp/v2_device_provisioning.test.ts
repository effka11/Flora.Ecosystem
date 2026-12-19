import { beforeEach, describe, expect, it, vi } from "vitest";

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";

const runtimeState: {
  host: { deviceBundles: (owner: string) => Promise<Record<string, unknown>> } | null;
} = { host: null };

vi.mock("./v2_runtime_expo", () => ({
  floraV2Runtime: { host: () => runtimeState.host },
}));
vi.mock("./v2_history_backup", () => ({
  syncV2HistoryBackupForOwner: vi.fn(async () => undefined),
}));
vi.mock("./v2_auto_approve_consent", () => ({
  postV2AutoApproveConsent: vi.fn(async () => ({ ok: false })),
}));
vi.mock("./v2_device_bootstrap", () => ({
  bootstrapV2DeviceForOwner: vi.fn(async () => ({ kind: "failed" })),
}));
vi.mock("./v2_device_identity", () => ({
  getOrCreateStoredV2DeviceUuid: vi.fn(() => DEVICE),
}));
vi.mock("./v2_enrollment_api", () => ({
  getV2EnrollmentPrimaryEpoch: vi.fn(async () => ({ ok: false, code: "network" })),
}));
vi.mock("@flora/client-core/auth", () => ({
  apiGetSecurityStatus: vi.fn(async () => ({
    twoFactorEnabled: false,
    emailVerified: true,
    phoneVerified: false,
    requireNewDeviceApproval: false,
    requireChatProtectionFromUntrustedDevices: false,
  })),
}));

import { useV2ProvisioningStore } from "@/stores/v2_provisioning_store";
import { seedV2ProvisioningFromLocalMaterial } from "./v2_device_provisioning";

const bundlesMock = vi.fn(async (_owner: string): Promise<Record<string, unknown>> => ({
  activeBundle: {},
  pendingBundle: {},
}));

beforeEach(() => {
  useV2ProvisioningStore.getState().clear();
  bundlesMock.mockReset();
  bundlesMock.mockResolvedValue({ activeBundle: {}, pendingBundle: {} });
  runtimeState.host = { deviceBundles: (owner) => bundlesMock(owner) };
});

describe("seedV2ProvisioningFromLocalMaterial", () => {
  it("seeds active from a locally stored active bundle before the first render", async () => {
    bundlesMock.mockResolvedValue({
      activeBundle: { deviceUuid: DEVICE },
      pendingBundle: {},
    });

    await seedV2ProvisioningFromLocalMaterial(`  ${OWNER.toUpperCase()}  `);

    expect(bundlesMock).toHaveBeenCalledWith(OWNER);
    expect(useV2ProvisioningStore.getState().byOwner[OWNER]).toEqual({ kind: "active" });
  });

  it("seeds pending when only a pending bundle exists", async () => {
    bundlesMock.mockResolvedValue({
      activeBundle: {},
      pendingBundle: { deviceUuid: ` ${DEVICE} ` },
    });

    await seedV2ProvisioningFromLocalMaterial(OWNER);

    expect(useV2ProvisioningStore.getState().byOwner[OWNER]).toMatchObject({ kind: "pending" });
  });

  it("leaves the store untouched without usable local material or a host", async () => {
    await seedV2ProvisioningFromLocalMaterial(OWNER);
    expect(useV2ProvisioningStore.getState().byOwner).toEqual({});

    runtimeState.host = null;
    await seedV2ProvisioningFromLocalMaterial(OWNER);
    expect(useV2ProvisioningStore.getState().byOwner).toEqual({});
  });

  it("swallows a failing local bundle read and never throws", async () => {
    bundlesMock.mockRejectedValue(new Error("native store failed"));

    await expect(seedV2ProvisioningFromLocalMaterial(OWNER)).resolves.toBeUndefined();
    expect(useV2ProvisioningStore.getState().byOwner).toEqual({});
  });
});
