import assert from "node:assert/strict";
import { after, beforeEach, describe, it } from "node:test";
import type {
  FrankingDisclosureDto,
  FrankingReviewerResult,
  FrankingServerKeyDto,
} from "@flora/client-core/api";
import type { FscpKeyStorageAdapter, FscpProfileRecord } from "@flora/client-core/fscp";
import {
  FSCP_FACADE_ERROR_CODES,
  FscpFacadeError,
  type FscpBootstrapProjection,
  type FscpFacade,
  type FscpProfileSummary,
} from "@flora/client-core/fscp/wasm";
import {
  GOV_FSCP_PROFILE_ID,
  GovFscpFacadeError,
  govClearAllFscpProfiles,
  govClearFscpProfile,
  govFscpResolve,
  govFscpSyncOnLogin,
  govReviewFrankingDisclosure,
  setGovFscpFacadeForTests,
  setGovFscpFrankingApiForTests,
  setGovFscpKeyStorageForTests,
} from "./wasm_facade";

type GovFacadeSurface = Pick<
  FscpFacade,
  | "profileLoad"
  | "profilePersist"
  | "profileClear"
  | "profileClearAll"
  | "resolveMaterial"
  | "syncOnLogin"
  | "reviewFrankingDisclosure"
>;

const readyProjection: FscpBootstrapProjection = {
  status: "ready",
  hasLocalMaterial: true,
  deviceKeyId: "device-1",
  keyEpochId: "epoch-1",
  agreementPublicKeyBase64Url: "agreement-public",
  signingPublicKeyBase64Url: "signing-public",
};

const storedSummary: FscpProfileSummary = {
  ownerUserUuid: "owner-a",
  deviceKeyId: "device-1",
  keyEpochId: "epoch-1",
  agreementPublicKeyBase64Url: "agreement-public",
  deviceAgreementPublicKeyBase64Url: "device-agreement-public",
  signingPublicKeyBase64Url: "signing-public",
  deviceSigningPublicKeyBase64Url: "device-signing-public",
  hasDeviceHalves: true,
};

const legacyRecord: FscpProfileRecord = {
  agreementPrivateB64: "legacy-agreement",
  signingPrivateB64: "legacy-signing",
  deviceUuidFromServer: null,
};

const reviewerResult: FrankingReviewerResult = { blocks: null, verified: { ok: true } };

type FacadeCalls = {
  profileLoad: Array<Parameters<GovFacadeSurface["profileLoad"]>>;
  profilePersist: Array<Parameters<GovFacadeSurface["profilePersist"]>>;
  profileClear: Array<Parameters<GovFacadeSurface["profileClear"]>>;
  profileClearAll: Array<Parameters<GovFacadeSurface["profileClearAll"]>>;
  resolveMaterial: Array<Parameters<GovFacadeSurface["resolveMaterial"]>>;
  syncOnLogin: Array<Parameters<GovFacadeSurface["syncOnLogin"]>>;
  reviewFrankingDisclosure: Array<Parameters<GovFacadeSurface["reviewFrankingDisclosure"]>>;
};

type FakeFacade = Readonly<{ surface: GovFacadeSurface; calls: FacadeCalls }>;

function fakeFacade(overrides: Partial<GovFacadeSurface> = {}): FakeFacade {
  const calls: FacadeCalls = {
    profileLoad: [],
    profilePersist: [],
    profileClear: [],
    profileClearAll: [],
    resolveMaterial: [],
    syncOnLogin: [],
    reviewFrankingDisclosure: [],
  };
  const recorded: GovFacadeSurface = {
    async profileLoad(params) {
      calls.profileLoad.push([params]);
      return null;
    },
    async profilePersist(params) {
      calls.profilePersist.push([params]);
      return { revision: 1 };
    },
    async profileClear(params) {
      calls.profileClear.push([params]);
    },
    async profileClearAll(params) {
      calls.profileClearAll.push([params]);
    },
    async resolveMaterial(params) {
      calls.resolveMaterial.push([params]);
      return readyProjection;
    },
    async syncOnLogin(params) {
      calls.syncOnLogin.push([params]);
      return { bootstrap: readyProjection, backupUploaded: false };
    },
    async reviewFrankingDisclosure(params) {
      calls.reviewFrankingDisclosure.push([params]);
      return reviewerResult;
    },
  };
  return { surface: { ...recorded, ...overrides }, calls };
}

function installFacade(fake: FakeFacade): FakeFacade {
  setGovFscpFacadeForTests(fake.surface as unknown as FscpFacade);
  return fake;
}

type StorageFixture = Readonly<{
  storage: FscpKeyStorageAdapter;
  getProfileCalls: string[];
  setProfileCalls: Array<Readonly<{ ownerNorm: string; record: FscpProfileRecord }>>;
  clearProfileCalls: string[];
  clearAllProfilesCalls: { count: number };
  setGetProfileResult(record: FscpProfileRecord | null): void;
}>;

function createStorageFixture(): StorageFixture {
  const state: { getProfileResult: FscpProfileRecord | null } = { getProfileResult: null };
  const getProfileCalls: string[] = [];
  const setProfileCalls: Array<Readonly<{ ownerNorm: string; record: FscpProfileRecord }>> = [];
  const clearProfileCalls: string[] = [];
  const clearAllProfilesCalls = { count: 0 };
  const storage: FscpKeyStorageAdapter = {
    async getProfile(ownerNorm) {
      getProfileCalls.push(ownerNorm);
      return state.getProfileResult;
    },
    async setProfile(ownerNorm, record) {
      setProfileCalls.push({ ownerNorm, record });
    },
    async clearProfile(ownerNorm) {
      clearProfileCalls.push(ownerNorm);
    },
    async clearAllProfiles() {
      clearAllProfilesCalls.count += 1;
    },
  };
  return {
    storage,
    getProfileCalls,
    setProfileCalls,
    clearProfileCalls,
    clearAllProfilesCalls,
    setGetProfileResult(record) {
      state.getProfileResult = record;
    },
  };
}

let storageFixture: StorageFixture;

beforeEach(() => {
  setGovFscpFacadeForTests(null);
  setGovFscpFrankingApiForTests(null);
  storageFixture = createStorageFixture();
  setGovFscpKeyStorageForTests(storageFixture.storage);
});

after(() => {
  setGovFscpFacadeForTests(null);
  setGovFscpFrankingApiForTests(null);
  setGovFscpKeyStorageForTests(null);
});

describe("govFscpResolve", () => {
  it("migrates a legacy record once and resolves with the frozen restore-only flags", async () => {
    let loadCount = 0;
    const fake = installFacade(
      fakeFacade({
        profileLoad: async () => {
          loadCount += 1;
          return loadCount === 1 ? null : storedSummary;
        },
      }),
    );
    storageFixture.setGetProfileResult(legacyRecord);

    const first = await govFscpResolve("  Owner-A  ", {
      accountPassword: "account-password",
      forceRestoreFromBackupOnLogin: true,
    });
    await govFscpResolve("Owner-A");

    assert.deepEqual(storageFixture.getProfileCalls, ["owner-a"]);
    assert.deepEqual(fake.calls.profilePersist, [
      [
        {
          ownerUserUuid: "owner-a",
          profileId: GOV_FSCP_PROFILE_ID,
          recordJson: JSON.stringify(legacyRecord),
        },
      ],
    ]);
    assert.deepEqual(storageFixture.clearProfileCalls, ["owner-a"]);
    assert.deepEqual(fake.calls.resolveMaterial[0], [
      {
        ownerUserUuid: "owner-a",
        profileId: GOV_FSCP_PROFILE_ID,
        accountPassword: "account-password",
        preferBackupOverLocal: false,
        forceRestoreFromBackupOnLogin: true,
      },
    ]);
    assert.deepEqual(first, {
      status: "ready",
      deviceKeyId: "device-1",
      hasLocalMaterial: true,
    });
    assert.ok(!("keyEpochId" in first));
    assert.ok(!("agreementPublicKeyBase64Url" in first));
    assert.ok(!("signingPublicKeyBase64Url" in first));
  });

  it("does not persist the legacy record when the sealed store already holds a profile", async () => {
    const fake = installFacade(fakeFacade({ profileLoad: async () => storedSummary }));
    storageFixture.setGetProfileResult(legacyRecord);

    await govFscpResolve("owner-a");

    assert.equal(storageFixture.getProfileCalls.length, 0);
    assert.equal(fake.calls.profilePersist.length, 0);
    assert.equal(storageFixture.clearProfileCalls.length, 0);
    assert.deepEqual(fake.calls.resolveMaterial, [
      [
        {
          ownerUserUuid: "owner-a",
          profileId: GOV_FSCP_PROFILE_ID,
          preferBackupOverLocal: false,
        },
      ],
    ]);
  });

  it("does not raise the legacy keys again on a later resolve", async () => {
    let loadCount = 0;
    installFacade(
      fakeFacade({
        profileLoad: async () => {
          loadCount += 1;
          return loadCount === 1 ? null : storedSummary;
        },
      }),
    );
    storageFixture.setGetProfileResult(legacyRecord);

    await govFscpResolve("owner-a");
    await govFscpResolve("owner-a");

    assert.equal(storageFixture.getProfileCalls.length, 1);
    assert.equal(storageFixture.clearProfileCalls.length, 1);
  });

  it("surfaces a facade code instead of falling back to TS crypto", async () => {
    installFacade(
      fakeFacade({
        resolveMaterial: async () => {
          throw new FscpFacadeError(
            "FSCP facade failed (code 23)",
            FSCP_FACADE_ERROR_CODES.profileNotStored,
          );
        },
      }),
    );

    await assert.rejects(govFscpResolve("owner-a"), (error: unknown) => {
      assert.ok(error instanceof GovFscpFacadeError);
      assert.equal(error.code, "facade");
      assert.equal(error.facadeCode, FSCP_FACADE_ERROR_CODES.profileNotStored);
      return true;
    });
  });

  it("rejects an empty owner with a typed error", async () => {
    await assert.rejects(govFscpResolve("   "), GovFscpFacadeError);
    assert.equal(storageFixture.getProfileCalls.length, 0);
  });
});

describe("govFscpSyncOnLogin", () => {
  it("passes the frozen sync flags and the authoritative overwrite option", async () => {
    const fake = installFacade(fakeFacade());

    const result = await govFscpSyncOnLogin("  Owner-B  ", "account-password", {
      authoritativeOverwrite: true,
    });
    await govFscpSyncOnLogin("owner-b", "account-password");

    assert.deepEqual(fake.calls.syncOnLogin, [
      [
        {
          ownerUserUuid: "owner-b",
          profileId: GOV_FSCP_PROFILE_ID,
          accountPassword: "account-password",
          preferBackupOverLocal: false,
          forceRestoreFromBackupOnLogin: true,
          autoPublishOnMismatch: false,
          authoritativeOverwrite: true,
        },
      ],
      [
        {
          ownerUserUuid: "owner-b",
          profileId: GOV_FSCP_PROFILE_ID,
          accountPassword: "account-password",
          preferBackupOverLocal: false,
          forceRestoreFromBackupOnLogin: true,
          autoPublishOnMismatch: false,
          authoritativeOverwrite: false,
        },
      ],
    ]);
    assert.deepEqual(result, { bootstrap: readyProjection, backupUploaded: false });
  });
});

describe("govClearFscpProfile", () => {
  it("clears the sealed profile and the legacy vault record", async () => {
    const fake = installFacade(fakeFacade());

    await govClearFscpProfile("  Owner-A  ");

    assert.deepEqual(fake.calls.profileClear, [
      [{ ownerUserUuid: "owner-a", profileId: GOV_FSCP_PROFILE_ID }],
    ]);
    assert.deepEqual(storageFixture.clearProfileCalls, ["owner-a"]);
  });

  it("still wipes the legacy vault record when the sealed clear fails", async () => {
    installFacade(
      fakeFacade({
        profileClear: async () => {
          throw new Error("sealed store unavailable");
        },
      }),
    );

    assert.equal(await govClearFscpProfile("owner-a"), undefined);

    assert.deepEqual(storageFixture.clearProfileCalls, ["owner-a"]);
  });
});

describe("govClearAllFscpProfiles", () => {
  it("clears every sealed profile of the origin and every legacy record", async () => {
    const fake = installFacade(fakeFacade());

    await govClearAllFscpProfiles();

    assert.deepEqual(fake.calls.profileClearAll, [[{ profileId: GOV_FSCP_PROFILE_ID }]]);
    assert.equal(storageFixture.clearAllProfilesCalls.count, 1);
  });

  it("still wipes the legacy records when the sealed clear-all fails", async () => {
    installFacade(
      fakeFacade({
        profileClearAll: async () => {
          throw new Error("sealed store unavailable");
        },
      }),
    );

    assert.equal(await govClearAllFscpProfiles(), undefined);

    assert.equal(storageFixture.clearAllProfilesCalls.count, 1);
  });
});

describe("govReviewFrankingDisclosure", () => {
  it("fetches both DTOs and forwards exactly the frozen review params", async () => {
    const disclosure: FrankingDisclosureDto = {
      disclosureCiphertext: "disclosure-ciphertext",
      wraps: [{ deviceUuid: "device-1", wrappedKey: "wrapped-key" }],
      serverFrankReceipt: null,
      frankTagBase64Url: null,
      verificationStatus: "verifiable",
    };
    const serverKey: FrankingServerKeyDto = {
      serverFrankingKeyId: "server-key-1",
      publicKeyBase64Url: "server-franking-public-key",
      wrapTargets: {
        items: [],
        ownItems: [
          {
            userUuid: "owner-a",
            deviceUuid: "device-1",
            agreementPublicKeyBase64Url: "agreement-public-key",
          },
        ],
      },
      reviewerRosterReady: true,
    };
    const disclosureCalls: string[] = [];
    let serverKeyCalls = 0;
    setGovFscpFrankingApiForTests({
      disclosure: async (reportUuid) => {
        disclosureCalls.push(reportUuid);
        return disclosure;
      },
      serverKey: async () => {
        serverKeyCalls += 1;
        return serverKey;
      },
    });
    const fake = installFacade(fakeFacade());

    const reviewed = await govReviewFrankingDisclosure({
      reportUuid: "report-1",
      persistedMessageUuid: "message-1",
      viewerUserUuid: "owner-a",
    });

    assert.deepEqual(disclosureCalls, ["report-1"]);
    assert.equal(serverKeyCalls, 1);
    assert.deepEqual(fake.calls.reviewFrankingDisclosure, [
      [
        {
          ownerUserUuid: "owner-a",
          profileId: GOV_FSCP_PROFILE_ID,
          persistedMessageUuid: "message-1",
          viewerUserUuid: "owner-a",
          disclosureCiphertext: "disclosure-ciphertext",
          wraps: [{ deviceUuid: "device-1", wrappedKey: "wrapped-key" }],
          ownItems: [
            { deviceUuid: "device-1", agreementPublicKeyBase64Url: "agreement-public-key" },
          ],
          serverFrankingPublicKeyBase64Url: "server-franking-public-key",
        },
      ],
    ]);
    assert.deepEqual(reviewed, reviewerResult);
  });
});
