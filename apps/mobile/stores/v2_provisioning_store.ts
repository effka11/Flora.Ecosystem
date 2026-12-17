import { create } from "zustand";

import type { V2DeviceProvisioningResult } from "@/lib/fscp/v2_device_provisioning_core";
import { v2ProvisioningOwnsEncryption } from "@/lib/fscp/v2_provisioning_status";

type V2ProvisioningState = {
  /** Normalized owner -> last authoritative v2 provisioning verdict (process-local). */
  byOwner: Record<string, V2DeviceProvisioningResult>;
  /** Record a verdict; non-authoritative attempts never overwrite a known v2 lifecycle state. */
  record: (ownerUserUuid: string, result: V2DeviceProvisioningResult) => void;
  clear: () => void;
};

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

export const useV2ProvisioningStore = create<V2ProvisioningState>((set) => ({
  byOwner: {},
  record(ownerUserUuid, result) {
    if (!v2ProvisioningOwnsEncryption(result)) return;
    const owner = normalizeOwner(ownerUserUuid);
    if (!owner) return;
    set((state) => ({ byOwner: { ...state.byOwner, [owner]: result } }));
  },
  clear() {
    set({ byOwner: {} });
  },
}));
