import assert from "node:assert/strict";
import test from "node:test";
import type { FscpKeyStorageAdapter, FscpProfileRecord } from "@flora/client-core/fscp";
import type { FscpFacade } from "@flora/client-core/fscp/wasm";
import { setFscpFacadeHarnessForTests } from "./facade.js";
import { clearFscpDeviceMaterial, clearFscpMaterialForUser } from "./keys.js";

const OWNER = "11111111-1111-4111-8111-111111111111";

type MemoryStorage = Readonly<{
  adapter: FscpKeyStorageAdapter;
  cleared: string[];
  clearedAll: () => boolean;
}>;

function memoryStorage(): MemoryStorage {
  const cleared: string[] = [];
  let all = false;
  return {
    adapter: {
      getProfile: async (_ownerNorm: string): Promise<FscpProfileRecord | null> => null,
      setProfile: async (_ownerNorm: string, _record: FscpProfileRecord): Promise<void> => undefined,
      clearProfile: async (ownerNorm: string): Promise<void> => {
        cleared.push(ownerNorm);
      },
      clearAllProfiles: async (): Promise<void> => {
        all = true;
      },
    },
    cleared,
    clearedAll: () => all,
  };
}

/** The facade is broken: its clear entries reject, the vault must still be wiped. */
function failingFacade(): FscpFacade {
  return {
    setTransport: () => undefined,
    profileClear: async () => {
      throw new Error("facade down");
    },
    profileClearAll: async () => {
      throw new Error("facade down");
    },
  } as unknown as FscpFacade;
}

test("a facade failure still wipes the vault profile", async () => {
  const storage = memoryStorage();
  setFscpFacadeHarnessForTests({
    loadFacade: async () => failingFacade(),
    readRecordJson: async () => null,
  });
  try {
    await assert.rejects(
      () => clearFscpMaterialForUser(`  ${OWNER.toUpperCase()}  `, storage.adapter),
      /facade down/,
    );
    assert.deepEqual(storage.cleared, [OWNER]);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a facade failure still wipes every vault profile", async () => {
  const storage = memoryStorage();
  setFscpFacadeHarnessForTests({
    loadFacade: async () => failingFacade(),
    readRecordJson: async () => null,
  });
  try {
    await assert.rejects(() => clearFscpDeviceMaterial(storage.adapter), /facade down/);
    assert.equal(storage.clearedAll(), true);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});
