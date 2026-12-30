import assert from "node:assert/strict";
import test from "node:test";
import {
  clearV2BackupPassphrase,
  generateV2BackupPassphrase,
  getOrCreateV2BackupPassphrase,
  loadV2BackupPassphrase,
  storeV2BackupPassphrase,
  V2_BACKUP_PASSPHRASE_KEY_PREFIX,
} from "./v2_backup_passphrase.js";
import {
  generateWrapKey,
  type FscpSealedVault,
  type SealedProfileBlob,
} from "./sealed_vault.js";

const OWNER = "11111111-1111-4111-8111-111111111111";

async function memoryVault(): Promise<{
  vault: FscpSealedVault;
  entries: Map<string, SealedProfileBlob>;
}> {
  let wrapKey: CryptoKey | null = null;
  const entries = new Map<string, SealedProfileBlob>();
  const vault: FscpSealedVault = {
    async ensureWrapKey() {
      if (wrapKey === null) wrapKey = await generateWrapKey();
      return wrapKey;
    },
    async getSealed(ownerNorm) {
      return entries.get(ownerNorm) ?? null;
    },
    async putSealed(ownerNorm, blob) {
      entries.set(ownerNorm, blob);
    },
    async deleteSealed(ownerNorm) {
      entries.delete(ownerNorm);
    },
    async clearAllSealed() {
      entries.clear();
    },
  };
  return { vault, entries };
}

test("generateV2BackupPassphrase emits 32 bytes as unpadded base64url", () => {
  const passphrase = generateV2BackupPassphrase();
  assert.match(passphrase, /^[A-Za-z0-9_-]{43}$/);
  assert.notEqual(generateV2BackupPassphrase(), passphrase);
});

test("store and load round-trip through the sealed vault under the reserved key", async () => {
  const { vault, entries } = await memoryVault();
  await storeV2BackupPassphrase(OWNER, "secret-passphrase", { vault });

  const key = `${V2_BACKUP_PASSPHRASE_KEY_PREFIX}${OWNER}`;
  assert.ok(entries.has(key));
  const blob = entries.get(key);
  assert.ok(blob);
  assert.equal(JSON.stringify(blob).includes("secret-passphrase"), false);
  assert.equal(await loadV2BackupPassphrase(OWNER, { vault }), "secret-passphrase");
  assert.equal(await loadV2BackupPassphrase(`  ${OWNER.toUpperCase()}  `, { vault }), "secret-passphrase");
  assert.equal(
    await loadV2BackupPassphrase("22222222-2222-4222-8222-222222222222", { vault }),
    null,
  );
});

test("getOrCreateV2BackupPassphrase reuses the stored value and generates once", async () => {
  const { vault } = await memoryVault();
  let generated = 0;
  const generate = () => {
    generated += 1;
    return `generated-${generated}`;
  };

  const first = await getOrCreateV2BackupPassphrase(OWNER, { vault, generate });
  const second = await getOrCreateV2BackupPassphrase(OWNER, { vault, generate });

  assert.equal(first, "generated-1");
  assert.equal(second, "generated-1");
  assert.equal(generated, 1);
});

test("clearV2BackupPassphrase removes only the owner's secret", async () => {
  const { vault } = await memoryVault();
  await storeV2BackupPassphrase(OWNER, "pass", { vault });
  await clearV2BackupPassphrase(OWNER, { vault });
  assert.equal(await loadV2BackupPassphrase(OWNER, { vault }), null);
  await clearV2BackupPassphrase("", { vault });
});

test("storeV2BackupPassphrase rejects a blank owner or passphrase", async () => {
  const { vault } = await memoryVault();
  await assert.rejects(() => storeV2BackupPassphrase("   ", "pass", { vault }), /owner/);
  await assert.rejects(() => storeV2BackupPassphrase(OWNER, "   ", { vault }), /passphrase/);
});
