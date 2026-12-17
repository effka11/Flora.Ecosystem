import assert from "node:assert/strict";
import test from "node:test";

import type { E2eV2Fetch } from "../messaging_e2e_v2_api.js";
import {
  autoApprovePendingV2Devices,
  V2_AUTO_APPROVE_INTERVAL_MS,
  type V2AutoApproveDeps,
} from "./v2_auto_approve.js";
import type {
  V2PendingDevicesForOwner,
  V2RecoverPendingDeps,
  V2RecoverPendingParams,
  V2RecoverPendingResult,
} from "./v2_device_recovery_source.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const OWN_DEVICE = "33333333-3333-4333-8333-333333333333";
const TARGET_A = "44444444-4444-4444-8444-444444444444";
const TARGET_B = "55555555-5555-4555-8555-555555555555";
const TARGET_KEY = "66666666-6666-4666-8666-666666666666";

function pending(
  autoApproveDeviceUuids: string[],
  primaryKeyEpochId: string | null = EPOCH,
): V2PendingDevicesForOwner {
  return {
    primaryKeyEpochId,
    devices: autoApproveDeviceUuids.map((deviceUuid) => ({ deviceUuid, deviceKeyId: TARGET_KEY })),
    autoApproveDeviceUuids,
  };
}

function sent(params: V2RecoverPendingParams): V2RecoverPendingResult {
  return {
    kind: "sent",
    recoveryRequestId: "recovery-1",
    expiresAt: "2026-01-02T03:30:00.000Z",
    targetDeviceUuid: params.targetDeviceUuid,
  };
}

test("the auto-approve interval is 20 seconds", () => {
  assert.equal(V2_AUTO_APPROVE_INTERVAL_MS, 20_000);
});

test("autoApprovePendingV2Devices returns empty for a blank owner without listing", async () => {
  let listed = 0;
  const result = await autoApprovePendingV2Devices("   ", {
    listPending: async () => {
      listed += 1;
      return pending([TARGET_A]);
    },
  });

  assert.deepEqual(result, { approved: [], failed: [] });
  assert.equal(listed, 0);
});

test("autoApprovePendingV2Devices returns empty when there is no epoch or no pending list", async () => {
  const cases = [pending([]), pending([TARGET_A], null), pending([TARGET_A], "   ")];
  for (const list of cases) {
    let recovered = 0;
    const result = await autoApprovePendingV2Devices(OWNER, {
      listPending: async () => list,
      getOwnDeviceUuid: () => OWN_DEVICE,
      recover: async (params) => {
        recovered += 1;
        return sent(params);
      },
    });

    assert.deepEqual(result, { approved: [], failed: [] });
    assert.equal(recovered, 0);
  }
});

test("autoApprovePendingV2Devices returns empty when the own device id cannot be read", async () => {
  let recovered = 0;
  const result = await autoApprovePendingV2Devices(OWNER, {
    listPending: async () => pending([TARGET_A]),
    getOwnDeviceUuid: () => {
      throw new Error("storage blocked");
    },
    recover: async (params) => {
      recovered += 1;
      return sent(params);
    },
  });

  assert.deepEqual(result, { approved: [], failed: [] });
  assert.equal(recovered, 0);
});

test("autoApprovePendingV2Devices skips the own device and duplicates", async () => {
  const fetchImpl: E2eV2Fetch = async () => new Response();
  const paramsList: V2RecoverPendingParams[] = [];
  const depsList: V2RecoverPendingDeps[] = [];
  const result = await autoApprovePendingV2Devices(OWNER, {
    fetchImpl,
    listPending: async () =>
      pending([` ${OWN_DEVICE.toUpperCase()} `, TARGET_A, ` ${TARGET_A} `, TARGET_B]),
    getOwnDeviceUuid: () => OWN_DEVICE,
    recover: async (params, recoverDeps) => {
      paramsList.push(params);
      depsList.push(recoverDeps);
      return sent(params);
    },
  });

  assert.deepEqual(result, { approved: [TARGET_A, TARGET_B], failed: [] });
  assert.deepEqual(
    paramsList.map((params) => params.targetDeviceUuid),
    [TARGET_A, TARGET_B],
  );
  assert.equal(paramsList[0]?.ownerUserUuid, OWNER);
  assert.equal(paramsList[0]?.keyEpochId, EPOCH);
  assert.equal(depsList[0]?.fetchImpl, fetchImpl);
  assert.equal(depsList[0]?.getOwnDeviceUuid?.(), OWN_DEVICE);
  assert.equal(
    await depsList[0]?.confirm({ deviceUuid: TARGET_A, deviceKeyId: TARGET_KEY, fingerprintHex: "abc" }),
    true,
  );
});

test("autoApprovePendingV2Devices approves a pending device", async () => {
  const fetchImpl: E2eV2Fetch = async () => new Response();
  const result = await autoApprovePendingV2Devices(OWNER, {
    fetchImpl,
    listPending: async () => pending([TARGET_A]),
    getOwnDeviceUuid: () => OWN_DEVICE,
    recover: async (params, recoverDeps) => {
      assert.equal(params.targetDeviceUuid, TARGET_A);
      assert.equal(recoverDeps.fetchImpl, fetchImpl);
      return sent(params);
    },
  });

  assert.deepEqual(result, { approved: [TARGET_A], failed: [] });
});

test("autoApprovePendingV2Devices records a failed device and still approves the rest", async () => {
  const result = await autoApprovePendingV2Devices(OWNER, {
    listPending: async () => pending([TARGET_A, TARGET_B]),
    getOwnDeviceUuid: () => OWN_DEVICE,
    recover: async (params) => {
      if (params.targetDeviceUuid === TARGET_A) {
        return { kind: "failed", stage: "post", code: "messaging.e2e.recovery.failed" };
      }
      return sent(params);
    },
  });

  assert.deepEqual(result, {
    approved: [TARGET_B],
    failed: [{ deviceUuid: TARGET_A, code: "messaging.e2e.recovery.failed" }],
  });
});

test("autoApprovePendingV2Devices reports cancelled as failed", async () => {
  const result = await autoApprovePendingV2Devices(OWNER, {
    listPending: async () => pending([TARGET_A]),
    getOwnDeviceUuid: () => OWN_DEVICE,
    recover: async () => ({ kind: "cancelled", targetDeviceUuid: TARGET_A }),
  });

  assert.deepEqual(result, {
    approved: [],
    failed: [{ deviceUuid: TARGET_A, code: "cancelled" }],
  });
});

test("autoApprovePendingV2Devices contains a thrown recovery and processes the next device", async () => {
  const result = await autoApprovePendingV2Devices(OWNER, {
    listPending: async () => pending([TARGET_A, TARGET_B]),
    getOwnDeviceUuid: () => OWN_DEVICE,
    recover: async (params) => {
      if (params.targetDeviceUuid === TARGET_A) {
        throw new Error("network down");
      }
      return sent(params);
    },
  });

  assert.deepEqual(result, {
    approved: [TARGET_B],
    failed: [{ deviceUuid: TARGET_A, code: null }],
  });
});

test("autoApprovePendingV2Devices never throws when listing fails", async () => {
  const deps: V2AutoApproveDeps = {
    listPending: async () => {
      throw new Error("offline");
    },
  };

  const result = await autoApprovePendingV2Devices(OWNER, deps);

  assert.deepEqual(result, { approved: [], failed: [] });
});
