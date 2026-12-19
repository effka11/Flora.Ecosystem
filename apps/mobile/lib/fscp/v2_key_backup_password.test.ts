import { describe, expect, it, vi } from "vitest";

import type {
  FscpV2BackupOutcomeDto,
  FscpV2RotateKeyBackupPassphraseRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { reencryptV2BackupForPasswordChange } from "./v2_key_backup_password";

const OWNER = "owner-1";
const OLD_PASSWORD = "old-password-123";
const NEW_PASSWORD = "new-password-456";
const UPDATED_AT = "2026-12-17T10:00:00.000Z";

type RotateFn = (request: FscpV2RotateKeyBackupPassphraseRequest) => Promise<FscpV2BackupOutcomeDto>;

function rotateOutcome(overrides: Partial<FscpV2BackupOutcomeDto> = {}): FscpV2BackupOutcomeDto {
  return {
    requestId: 1,
    ownerUserUuid: OWNER,
    status: "rotated",
    epochsApplied: null,
    backupRevision: 2,
    code: null,
    ...overrides,
  };
}

function hostWith(rotate: RotateFn): {
  host: FscpV2Host;
  rotateKeyBackupPassphrase: ReturnType<typeof vi.fn<RotateFn>>;
} {
  const rotateKeyBackupPassphrase = vi.fn<RotateFn>(rotate);
  const unused = async (): Promise<never> => {
    throw new Error("the key-backup helper must touch only rotateKeyBackupPassphrase");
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
    rotateKeyBackupPassphrase,
    forgetSessions: () => {},
  };
  return { host, rotateKeyBackupPassphrase };
}

describe("reencryptV2BackupForPasswordChange", () => {
  it("sends one exact rotation request for a trimmed owner and returns rotated", async () => {
    const { host, rotateKeyBackupPassphrase } = hostWith(async () => rotateOutcome());

    await expect(
      reencryptV2BackupForPasswordChange(`  ${OWNER}  `, OLD_PASSWORD, NEW_PASSWORD, {
        host: () => host,
        updatedAt: () => UPDATED_AT,
      }),
    ).resolves.toBe("rotated");

    expect(rotateKeyBackupPassphrase).toHaveBeenCalledTimes(1);
    expect(rotateKeyBackupPassphrase).toHaveBeenCalledWith({
      ownerUserUuid: OWNER,
      oldPassword: OLD_PASSWORD,
      newPassword: NEW_PASSWORD,
      updatedAt: UPDATED_AT,
    });
  });

  it("reports missing when the server holds no key backup", async () => {
    const { host } = hostWith(async () =>
      rotateOutcome({ status: "missing", backupRevision: null, code: null }),
    );

    await expect(
      reencryptV2BackupForPasswordChange(OWNER, OLD_PASSWORD, NEW_PASSWORD, {
        host: () => host,
        updatedAt: () => UPDATED_AT,
      }),
    ).resolves.toBe("missing");
  });

  it("rejects without leaking the passwords when the rotation is rejected", async () => {
    const { host } = hostWith(async () =>
      rotateOutcome({ status: "rejected", backupRevision: null, code: "unreadable" }),
    );

    const failure = await reencryptV2BackupForPasswordChange(
      OWNER,
      OLD_PASSWORD,
      NEW_PASSWORD,
      { host: () => host, updatedAt: () => UPDATED_AT },
    ).catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(Error);
    const message = (failure as Error).message;
    expect(message).not.toContain(OLD_PASSWORD);
    expect(message).not.toContain(NEW_PASSWORD);
  });

  it("propagates a transport failure from the host", async () => {
    const { host } = hostWith(async () => {
      throw new Error("native transport failed");
    });

    await expect(
      reencryptV2BackupForPasswordChange(OWNER, OLD_PASSWORD, NEW_PASSWORD, {
        host: () => host,
        updatedAt: () => UPDATED_AT,
      }),
    ).rejects.toThrow("native transport failed");
  });

  it("skips blank inputs without touching the host", async () => {
    const { host, rotateKeyBackupPassphrase } = hostWith(async () => rotateOutcome());
    const deps = { host: () => host, updatedAt: () => UPDATED_AT };

    for (const [owner, oldPassword, newPassword] of [
      ["   ", OLD_PASSWORD, NEW_PASSWORD],
      [OWNER, "   ", NEW_PASSWORD],
      [OWNER, OLD_PASSWORD, "   "],
    ] as const) {
      await expect(
        reencryptV2BackupForPasswordChange(owner, oldPassword, newPassword, deps),
      ).resolves.toBe("skipped");
    }
    expect(rotateKeyBackupPassphrase).not.toHaveBeenCalled();
  });

  it("skips when the host is unavailable", async () => {
    await expect(
      reencryptV2BackupForPasswordChange(OWNER, OLD_PASSWORD, NEW_PASSWORD, {
        host: () => null,
        updatedAt: () => UPDATED_AT,
      }),
    ).resolves.toBe("skipped");
  });
});
