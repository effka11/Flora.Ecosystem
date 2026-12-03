import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  apiGetFrankingDisclosure,
  apiGetFrankingServerKey,
  type FrankingDisclosureDto,
  type FrankingReviewerResult,
  type FrankingServerKeyDto,
} from "@flora/client-core/api";
import type { FscpProfileRecord } from "@flora/client-core/fscp";
import {
  FSCP_FACADE_ERROR_CODES,
  FscpFacadeError,
  type FscpBootstrapProjection,
  type FscpFacade,
  type FscpProfileSummary,
} from "@flora/client-core/fscp/wasm";
import { govFscpKeyStorage } from "./storage";
import {
  GOV_FSCP_PROFILE_ID,
  GovFscpFacadeError,
  govClearAllFscpProfiles,
  govClearFscpProfile,
  govFscpResolve,
  govFscpSyncOnLogin,
  govReviewFrankingDisclosure,
  setGovFscpFacadeForTests,
} from "./wasm_facade";

vi.mock("../gov_api_client", () => ({ initGovApiClient: vi.fn() }));
vi.mock("./storage", () => ({
  govFscpKeyStorage: {
    getProfile: vi.fn(),
    clearProfile: vi.fn(),
    clearAllProfiles: vi.fn(),
  },
}));
vi.mock("@flora/client-core/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@flora/client-core/api")>();
  return {
    ...actual,
    apiGetFrankingDisclosure: vi.fn(),
    apiGetFrankingServerKey: vi.fn(),
  };
});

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

function fakeFacade(overrides: Partial<GovFacadeSurface> = {}): GovFacadeSurface {
  return {
    profileLoad: vi.fn(async () => null),
    profilePersist: vi.fn(async () => ({ revision: 1 })),
    profileClear: vi.fn(async () => undefined),
    profileClearAll: vi.fn(async () => undefined),
    resolveMaterial: vi.fn(async () => readyProjection),
    syncOnLogin: vi.fn(async () => ({ bootstrap: readyProjection, backupUploaded: false })),
    reviewFrankingDisclosure: vi.fn(async () => reviewerResult),
    ...overrides,
  };
}

function installFacade(surface: GovFacadeSurface): GovFacadeSurface {
  setGovFscpFacadeForTests(surface as unknown as FscpFacade);
  return surface;
}

describe("govFscpResolve", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setGovFscpFacadeForTests(null);
    vi.mocked(govFscpKeyStorage.getProfile).mockResolvedValue(null);
  });

  it("migrates a legacy record once and resolves with the frozen restore-only flags", async () => {
    const profileLoad = vi.fn<() => Promise<FscpProfileSummary | null>>();
    profileLoad.mockResolvedValueOnce(null).mockResolvedValueOnce(storedSummary);
    const fake = installFacade(fakeFacade({ profileLoad }));
    vi.mocked(govFscpKeyStorage.getProfile).mockResolvedValue(legacyRecord);

    const first = await govFscpResolve("  Owner-A  ", {
      accountPassword: "account-password",
      forceRestoreFromBackupOnLogin: true,
    });
    await govFscpResolve("Owner-A");

    expect(govFscpKeyStorage.getProfile).toHaveBeenCalledWith("owner-a");
    expect(fake.profilePersist).toHaveBeenCalledTimes(1);
    expect(fake.profilePersist).toHaveBeenCalledWith({
      ownerUserUuid: "owner-a",
      profileId: GOV_FSCP_PROFILE_ID,
      recordJson: JSON.stringify(legacyRecord),
    });
    expect(govFscpKeyStorage.clearProfile).toHaveBeenCalledWith("owner-a");
    expect(fake.resolveMaterial).toHaveBeenCalledWith({
      ownerUserUuid: "owner-a",
      profileId: GOV_FSCP_PROFILE_ID,
      accountPassword: "account-password",
      preferBackupOverLocal: false,
      forceRestoreFromBackupOnLogin: true,
    });
    expect(first).toEqual({
      status: "ready",
      deviceKeyId: "device-1",
      hasLocalMaterial: true,
    });
    expect(first).not.toHaveProperty("keyEpochId");
    expect(first).not.toHaveProperty("agreementPublicKeyBase64Url");
    expect(first).not.toHaveProperty("signingPublicKeyBase64Url");
  });

  it("does not persist the legacy record when the sealed store already holds a profile", async () => {
    const fake = installFacade(fakeFacade({ profileLoad: vi.fn(async () => storedSummary) }));
    vi.mocked(govFscpKeyStorage.getProfile).mockResolvedValue(legacyRecord);

    await govFscpResolve("owner-a");

    expect(govFscpKeyStorage.getProfile).not.toHaveBeenCalled();
    expect(fake.profilePersist).not.toHaveBeenCalled();
    expect(govFscpKeyStorage.clearProfile).not.toHaveBeenCalled();
    expect(fake.resolveMaterial).toHaveBeenCalledWith({
      ownerUserUuid: "owner-a",
      profileId: GOV_FSCP_PROFILE_ID,
      preferBackupOverLocal: false,
    });
  });

  it("does not raise the legacy keys again on a later resolve", async () => {
    const profileLoad = vi.fn<() => Promise<FscpProfileSummary | null>>();
    profileLoad.mockResolvedValueOnce(null).mockResolvedValueOnce(storedSummary);
    installFacade(fakeFacade({ profileLoad }));
    vi.mocked(govFscpKeyStorage.getProfile).mockResolvedValue(legacyRecord);

    await govFscpResolve("owner-a");
    await govFscpResolve("owner-a");

    expect(govFscpKeyStorage.getProfile).toHaveBeenCalledTimes(1);
    expect(govFscpKeyStorage.clearProfile).toHaveBeenCalledTimes(1);
  });

  it("surfaces a facade code instead of falling back to TS crypto", async () => {
    installFacade(
      fakeFacade({
        resolveMaterial: vi.fn(async () => {
          throw new FscpFacadeError(
            "FSCP facade failed (code 23)",
            FSCP_FACADE_ERROR_CODES.profileNotStored,
          );
        }),
      }),
    );

    await expect(govFscpResolve("owner-a")).rejects.toMatchObject({
      name: "GovFscpFacadeError",
      code: "facade",
      facadeCode: FSCP_FACADE_ERROR_CODES.profileNotStored,
    });
  });

  it("rejects an empty owner with a typed error", async () => {
    await expect(govFscpResolve("   ")).rejects.toBeInstanceOf(GovFscpFacadeError);
    expect(govFscpKeyStorage.getProfile).not.toHaveBeenCalled();
  });
});

describe("govFscpSyncOnLogin", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setGovFscpFacadeForTests(null);
    vi.mocked(govFscpKeyStorage.getProfile).mockResolvedValue(null);
  });

  it("passes the frozen sync flags and the authoritative overwrite option", async () => {
    const fake = installFacade(fakeFacade());

    const result = await govFscpSyncOnLogin("  Owner-B  ", "account-password", {
      authoritativeOverwrite: true,
    });
    await govFscpSyncOnLogin("owner-b", "account-password");

    expect(fake.syncOnLogin).toHaveBeenNthCalledWith(1, {
      ownerUserUuid: "owner-b",
      profileId: GOV_FSCP_PROFILE_ID,
      accountPassword: "account-password",
      preferBackupOverLocal: false,
      forceRestoreFromBackupOnLogin: true,
      autoPublishOnMismatch: false,
      authoritativeOverwrite: true,
    });
    expect(fake.syncOnLogin).toHaveBeenNthCalledWith(2, {
      ownerUserUuid: "owner-b",
      profileId: GOV_FSCP_PROFILE_ID,
      accountPassword: "account-password",
      preferBackupOverLocal: false,
      forceRestoreFromBackupOnLogin: true,
      autoPublishOnMismatch: false,
      authoritativeOverwrite: false,
    });
    expect(result).toEqual({ bootstrap: readyProjection, backupUploaded: false });
  });
});

describe("govClearFscpProfile", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setGovFscpFacadeForTests(null);
  });

  it("clears the sealed profile and the legacy vault record", async () => {
    const fake = installFacade(fakeFacade());

    await govClearFscpProfile("  Owner-A  ");

    expect(fake.profileClear).toHaveBeenCalledWith({
      ownerUserUuid: "owner-a",
      profileId: GOV_FSCP_PROFILE_ID,
    });
    expect(govFscpKeyStorage.clearProfile).toHaveBeenCalledWith("owner-a");
  });

  it("still wipes the legacy vault record when the sealed clear fails", async () => {
    installFacade(
      fakeFacade({
        profileClear: vi.fn(async () => {
          throw new Error("sealed store unavailable");
        }),
      }),
    );

    await expect(govClearFscpProfile("owner-a")).resolves.toBeUndefined();

    expect(govFscpKeyStorage.clearProfile).toHaveBeenCalledWith("owner-a");
  });
});

describe("govClearAllFscpProfiles", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setGovFscpFacadeForTests(null);
  });

  it("clears every sealed profile of the origin and every legacy record", async () => {
    const fake = installFacade(fakeFacade());

    await govClearAllFscpProfiles();

    expect(fake.profileClearAll).toHaveBeenCalledWith({ profileId: GOV_FSCP_PROFILE_ID });
    expect(govFscpKeyStorage.clearAllProfiles).toHaveBeenCalledTimes(1);
  });

  it("still wipes the legacy records when the sealed clear-all fails", async () => {
    installFacade(
      fakeFacade({
        profileClearAll: vi.fn(async () => {
          throw new Error("sealed store unavailable");
        }),
      }),
    );

    await expect(govClearAllFscpProfiles()).resolves.toBeUndefined();

    expect(govFscpKeyStorage.clearAllProfiles).toHaveBeenCalledTimes(1);
  });
});

describe("govReviewFrankingDisclosure", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setGovFscpFacadeForTests(null);
  });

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
    vi.mocked(apiGetFrankingDisclosure).mockResolvedValue(disclosure);
    vi.mocked(apiGetFrankingServerKey).mockResolvedValue(serverKey);
    const fake = installFacade(fakeFacade());

    const reviewed = await govReviewFrankingDisclosure({
      reportUuid: "report-1",
      persistedMessageUuid: "message-1",
      viewerUserUuid: "owner-a",
    });

    expect(apiGetFrankingDisclosure).toHaveBeenCalledWith("report-1");
    expect(apiGetFrankingServerKey).toHaveBeenCalledTimes(1);
    expect(fake.reviewFrankingDisclosure).toHaveBeenCalledWith({
      ownerUserUuid: "owner-a",
      profileId: GOV_FSCP_PROFILE_ID,
      persistedMessageUuid: "message-1",
      viewerUserUuid: "owner-a",
      disclosureCiphertext: "disclosure-ciphertext",
      wraps: [{ deviceUuid: "device-1", wrappedKey: "wrapped-key" }],
      ownItems: [{ deviceUuid: "device-1", agreementPublicKeyBase64Url: "agreement-public-key" }],
      serverFrankingPublicKeyBase64Url: "server-franking-public-key",
    });
    expect(reviewed).toEqual(reviewerResult);
  });
});
