/**
 * Bootstrap orchestration for the web FCS-2 flows.
 *
 * The web kernel needs a backup passphrase when it creates the first v2 primary epoch. The product
 * uses the account password as that passphrase (D72/D40 amendment), so a device that later proves
 * the same password can open the server key backup. Credentials stay in memory and are never
 * logged or returned.
 */

import {
  submitV2Bootstrap,
  type V2BootstrapSubmitDeps,
  type V2BootstrapSubmitInput,
  type V2BootstrapSubmitResult,
} from "./v2_bootstrap_gate";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";

/** Injectable seams of the auto-passphrase bootstrap helpers. */
export type V2AutoBootstrapDeps = V2BootstrapSubmitDeps &
  Readonly<{
    getPassphrase?: (ownerUserUuid: string) => Promise<string>;
    deviceUuid?: () => string;
    newUuid?: () => string;
    submit?: (
      input: V2BootstrapSubmitInput,
      deps?: V2BootstrapSubmitDeps,
    ) => Promise<V2BootstrapSubmitResult>;
  }>;

export type V2AutoBootstrapInitialParams = Readonly<{
  ownerUserUuid: string;
  /** Explicit UI confirmation id; generated when omitted (new-account silent bootstrap). */
  uxConfirmationId?: string;
  deviceUuid?: string;
  /** Account password the first backup is sealed under; required unless a test seam overrides it. */
  password?: string;
}>;

async function resolveBackupPassphrase(
  owner: string,
  password: string | undefined,
  deps: V2AutoBootstrapDeps,
): Promise<string> {
  if (deps.getPassphrase !== undefined) return deps.getPassphrase(owner);
  if (password === undefined || password.trim().length === 0) {
    throw new Error("Account password is required for the backup.");
  }
  return password;
}

export async function bootstrapV2InitialAccount(
  params: V2AutoBootstrapInitialParams,
  deps: V2AutoBootstrapDeps = {},
): Promise<V2BootstrapSubmitResult> {
  const owner = params.ownerUserUuid.trim();
  const newUuid = deps.newUuid ?? (() => crypto.randomUUID());
  const deviceUuid = params.deviceUuid?.trim() || (deps.deviceUuid ?? getOrCreateV2DeviceUuid)();
  const passphrase = await resolveBackupPassphrase(owner, params.password, deps);
  return (deps.submit ?? submitV2Bootstrap)(
    {
      state: "not_initialized",
      ownerUserUuid: owner,
      deviceUuid,
      uxConfirmationId: params.uxConfirmationId ?? newUuid(),
      passphrase,
    },
    deps,
  );
}

/** Input of {@link bootstrapV2ActiveAccount}: active legacy account creating its first v2 epoch. */
export type V2AutoBootstrapActiveParams = Readonly<{
  ownerUserUuid: string;
  uxConfirmationId: string;
  deviceUuid?: string;
  /** Pre-acquired step-up token from the fresh login; preferred over the password. */
  stepUpToken?: string;
  password?: string;
  twoFactorCode?: string;
}>;

export async function bootstrapV2ActiveAccount(
  params: V2AutoBootstrapActiveParams,
  deps: V2AutoBootstrapDeps = {},
): Promise<V2BootstrapSubmitResult> {
  const owner = params.ownerUserUuid.trim();
  const deviceUuid = params.deviceUuid?.trim() || (deps.deviceUuid ?? getOrCreateV2DeviceUuid)();
  const passphrase = await resolveBackupPassphrase(owner, params.password, deps);
  const input: V2BootstrapSubmitInput = {
    state: "active",
    ownerUserUuid: owner,
    deviceUuid,
    uxConfirmationId: params.uxConfirmationId,
    passphrase,
    ...(params.stepUpToken !== undefined && params.stepUpToken.trim().length > 0
      ? { stepUpToken: params.stepUpToken }
      : {}),
    ...(params.password !== undefined ? { password: params.password } : {}),
    ...(params.twoFactorCode !== undefined ? { twoFactorCode: params.twoFactorCode } : {}),
  };
  return (deps.submit ?? submitV2Bootstrap)(input, deps);
}

export type { V2BootstrapSubmitDeps, V2BootstrapSubmitResult };
