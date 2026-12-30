import assert from "node:assert/strict";
import test from "node:test";
import type {
  FscpV2Facade,
  FscpV2RotateBackupPassphraseRequest,
} from "@flora/client-core/fscp/v2";
import {
  migrateLegacyV2BackupPassphrase,
  reencryptV2BackupForPasswordChange,
  type V2KeyBackupPasswordDeps,
} from "./v2_key_backup_password.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const UPDATED_AT = "2026-12-17T10:00:00.000Z";

type FakeRotateResult = number | null | Error;

function setup(
  results: FakeRotateResult[],
  legacy: string | null = null,
): {
  requests: FscpV2RotateBackupPassphraseRequest[];
  calls: { facade: number; transport: number; cleared: number };
  deps: V2KeyBackupPasswordDeps;
} {
  const requests: FscpV2RotateBackupPassphraseRequest[] = [];
  const calls = { facade: 0, transport: 0, cleared: 0 };
  const facade: Pick<FscpV2Facade, "setTransport" | "rotateKeyBackupPassphrase"> = {
    setTransport: () => {
      calls.transport += 1;
    },
    rotateKeyBackupPassphrase: async (request) => {
      requests.push(request);
      const next = results.shift();
      if (next instanceof Error) throw next;
      return next ?? null;
    },
  };
  const deps: V2KeyBackupPasswordDeps = {
    getFacade: async () => {
      calls.facade += 1;
      return facade;
    },
    loadLegacyPassphrase: async () => legacy,
    clearLegacyPassphrase: async () => {
      calls.cleared += 1;
    },
    updatedAt: () => UPDATED_AT,
  };
  return { requests, calls, deps };
}

test("re-encrypts the backup from the old password to the new one and clears a legacy marker", async () => {
  const { requests, calls, deps } = setup([7], "legacy-passphrase");
  const outcome = await reencryptV2BackupForPasswordChange(
    OWNER,
    "old-account-password",
    "new-account-password",
    deps,
  );

  assert.equal(outcome, "resealed");
  assert.equal(calls.facade, 1);
  assert.equal(calls.transport, 1);
  assert.equal(calls.cleared, 1);
  assert.deepEqual(requests, [
    {
      oldPassword: "old-account-password",
      newPassword: "new-account-password",
      updatedAt: UPDATED_AT,
    },
  ]);
});

test("a missing server backup reports missing without falling back to the legacy value", async () => {
  const { requests, deps } = setup([null], "legacy-passphrase");
  const outcome = await reencryptV2BackupForPasswordChange(
    OWNER,
    "old-account-password",
    "new-account-password",
    deps,
  );

  assert.equal(outcome, "missing");
  assert.equal(requests.length, 1);
});

test("a legacy-sealed backup is re-sealed with the stored passphrase after the current one fails", async () => {
  const { requests, calls, deps } = setup(
    [new Error("unreadable"), 8],
    "legacy-passphrase",
  );
  const outcome = await reencryptV2BackupForPasswordChange(
    OWNER,
    "old-account-password",
    "new-account-password",
    deps,
  );

  assert.equal(outcome, "resealed");
  assert.equal(calls.cleared, 1);
  assert.deepEqual(
    requests.map((request) => request.oldPassword),
    ["old-account-password", "legacy-passphrase"],
  );
  assert.equal(requests[1]?.newPassword, "new-account-password");
});

test("a rotation failure without a usable legacy passphrase propagates", async () => {
  const { calls, deps } = setup([new Error("wrong password")], null);
  await assert.rejects(
    () =>
      reencryptV2BackupForPasswordChange(
        OWNER,
        "old-account-password",
        "new-account-password",
        deps,
      ),
    /wrong password/,
  );
  assert.equal(calls.cleared, 0);
});

test("blank inputs skip without opening the facade", async () => {
  const { calls, deps } = setup([], "legacy-passphrase");
  for (const [owner, oldPassword, newPassword] of [
    ["   ", "old", "new"],
    [OWNER, "   ", "new"],
    [OWNER, "old", "   "],
  ] as const) {
    assert.equal(
      await reencryptV2BackupForPasswordChange(owner, oldPassword, newPassword, deps),
      "skipped",
    );
  }
  assert.equal(calls.facade, 0);
});

test("legacy migration re-seals under the account password and clears the stored value", async () => {
  const { requests, calls, deps } = setup([11], "legacy-passphrase");
  const outcome = await migrateLegacyV2BackupPassphrase(OWNER, "account-password", deps);

  assert.equal(outcome, "resealed");
  assert.equal(calls.facade, 1);
  assert.equal(calls.transport, 1);
  assert.equal(calls.cleared, 1);
  assert.deepEqual(requests, [
    {
      oldPassword: "legacy-passphrase",
      newPassword: "account-password",
      updatedAt: UPDATED_AT,
    },
  ]);
});

test("legacy migration without a stored legacy value skips before opening the facade", async () => {
  const { calls, deps } = setup([], null);
  assert.equal(await migrateLegacyV2BackupPassphrase(OWNER, "account-password", deps), "skipped");
  assert.equal(calls.facade, 0);
});

test("legacy migration clears the stored value when it equals the password or no backup exists", async () => {
  const equal = setup([], "account-password");
  assert.equal(
    await migrateLegacyV2BackupPassphrase(OWNER, "account-password", equal.deps),
    "skipped",
  );
  assert.equal(equal.calls.facade, 0);
  assert.equal(equal.calls.cleared, 1);

  const missing = setup([null], "legacy-passphrase");
  assert.equal(
    await migrateLegacyV2BackupPassphrase(OWNER, "account-password", missing.deps),
    "missing",
  );
  assert.equal(missing.calls.cleared, 1);
});

test("legacy migration keeps the stored value when rotation fails", async () => {
  const { calls, deps } = setup([new Error("offline")], "legacy-passphrase");
  assert.equal(await migrateLegacyV2BackupPassphrase(OWNER, "account-password", deps), "skipped");
  assert.equal(calls.cleared, 0);
});
