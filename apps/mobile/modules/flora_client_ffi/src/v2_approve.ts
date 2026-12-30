/**
 * Portable v2 device-approval choreographer (`ApproveDeviceV2RequestDto`, §3.4).
 *
 * Composes the native approval signer and the injected HTTP port into one attempt: verify the
 * approving device is active in the account's current primary epoch, sign the §3.4 approval
 * preimage natively, POST it and map the server verdict. The approve only records the approval:
 * the target stays `pending` until its active §3.2 bundle is PUT (D30), and nothing is cached,
 * stored or retried here.
 *
 * Only the two injected ports touch the outside world: the native FFI `signDeviceApproval`
 * command and {@link FscpV2ApproveApi} (active-device read plus one approve POST). The HTTP and
 * storage adapters live in the host (`apps/mobile/lib`), so this layer stays import-free of HTTP,
 * Expo and React Native and runs in node vitest and in Hermes.
 */

import type { FscpV2SignDeviceApprovalRequest } from "./bridge";
import type { FscpV2Commands } from "./v2";
import { FscpV2HostError } from "./v2_host";

/** Server codes that map to an outcome instead of a generic approve rejection. */
export const FSCP_V2_APPROVE_CODES = {
  signatureInvalid: "messaging.e2e.devices.approval_signature_invalid",
  bundleRevisionConflict: "messaging.e2e.devices.bundle_revision_conflict",
  notAllowedInAccountState: "messaging.e2e.devices.not_allowed_in_current_account_state",
} as const;

/** One device listed as active in the current v2 primary epoch. */
export type FscpV2ApproveDeviceRef = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

/**
 * Result of reading the account's active devices; `primaryKeyEpochId: null` means the account
 * is not bootstrapped. A foreign or unknown account answers an empty list with 200, never 404,
 * so an unknown approving device surfaces as an absent list entry rather than a failed read.
 */
export type FscpV2ApproveActiveDevices =
  | Readonly<{
      ok: true;
      primaryKeyEpochId: string | null;
      devices: readonly FscpV2ApproveDeviceRef[];
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** Result of one approve POST; token fields are `null` when the server issued none. */
export type FscpV2ApprovePostResult =
  | Readonly<{
      ok: true;
      deviceUuid: string;
      trustedDeviceApprovalToken: string | null;
      trustedDeviceApprovalTokenExpiresAt: string | null;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** HTTP-facing port; the host owns the transport, retries and response decoding. */
export type FscpV2ApproveApi = {
  getActiveDevices(ownerUserUuid: string): Promise<FscpV2ApproveActiveDevices>;
  postApproval(
    params: Readonly<{
      keyEpochId: string;
      deviceUuid: string;
      approvingDeviceUuid: string;
      approvalSignatureBase64Url: string;
      approvalMlDsa65SignatureBase64Url: string;
      newDeviceKeyId: string;
      newDeviceSigningEd25519PublicKeyBase64Url: string;
      newDeviceSigningMlDsa65PublicKeyBase64Url: string;
    }>,
  ): Promise<FscpV2ApprovePostResult>;
};

/** Everything the caller knows before the approval; signatures are produced natively. */
export type FscpV2ApproveParams = Readonly<{
  ownerUserUuid: string;
  approvingDeviceUuid: string;
  keyEpochId: string;
  newDeviceUuid: string;
  newDeviceKeyId: string;
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
}>;

/** Terminal verdict of one approval attempt; only `approved` means the approval row was stored. */
export type FscpV2ApproveOutcome =
  | {
      kind: "approved";
      deviceUuid: string;
      approvalToken: string | null;
      approvalTokenExpiresAt: string | null;
    }
  | { kind: "not-active" }
  | { kind: "not-bootstrapped" }
  | { kind: "epoch-mismatch"; serverEpoch: string; expectedEpoch: string }
  | { kind: "signature-invalid"; code: string | null }
  | { kind: "account-state"; code: string | null }
  | { kind: "conflict"; code: string | null }
  | { kind: "rejected"; stage: "devices" | "approve"; status: number; code: string | null };

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** IDs compare case-insensitively, matching the native UUID canonicalization and the host facade. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function requireNonBlankString(value: unknown, field: string): void {
  if (!isNonBlankString(value)) {
    throw malformed(`approve params require a non-empty ${field}`);
  }
}

/**
 * Reject bad ids and keys before the active-device read, so a typo fails without an HTTP or FFI
 * side effect.
 */
function validateApproveParams(params: FscpV2ApproveParams): void {
  requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
  requireNonBlankString(params.approvingDeviceUuid, "approvingDeviceUuid");
  requireNonBlankString(params.keyEpochId, "keyEpochId");
  requireNonBlankString(params.newDeviceUuid, "newDeviceUuid");
  requireNonBlankString(params.newDeviceKeyId, "newDeviceKeyId");
  requireNonBlankString(
    params.newDeviceSigningEd25519PublicKeyBase64Url,
    "newDeviceSigningEd25519PublicKeyBase64Url",
  );
  requireNonBlankString(
    params.newDeviceSigningMlDsa65PublicKeyBase64Url,
    "newDeviceSigningMlDsa65PublicKeyBase64Url",
  );
}

/**
 * Bind the choreographer to its two ports.
 *
 * Flow: active-device read -> bootstrap check -> epoch comparison -> approver presence check ->
 * `signDeviceApproval` -> one `postApproval`. The approver status passed to the signer is always
 * `active`: the device list only contains active devices of the current primary epoch. FFI and
 * transport errors are not caught, so a broken native command or request rejects the attempt
 * unchanged.
 */
export function createFscpV2Approval(
  commands: Pick<FscpV2Commands, "signDeviceApproval">,
  api: FscpV2ApproveApi,
): { approve(params: FscpV2ApproveParams): Promise<FscpV2ApproveOutcome> } {
  const approve = async (params: FscpV2ApproveParams): Promise<FscpV2ApproveOutcome> => {
    validateApproveParams(params);

    const active = await api.getActiveDevices(params.ownerUserUuid);
    if (!active.ok) {
      return {
        kind: "rejected",
        stage: "devices",
        status: active.status,
        code: active.code,
      };
    }
    const serverEpoch = active.primaryKeyEpochId;
    if (serverEpoch === null) {
      return { kind: "not-bootstrapped" };
    }
    if (normalizeId(serverEpoch) !== normalizeId(params.keyEpochId)) {
      return { kind: "epoch-mismatch", serverEpoch, expectedEpoch: params.keyEpochId };
    }

    const approvingNorm = normalizeId(params.approvingDeviceUuid);
    const approvingIsActive = active.devices.some(
      (device) => normalizeId(device.deviceUuid) === approvingNorm,
    );
    if (!approvingIsActive) {
      return { kind: "not-active" };
    }

    const signRequest: FscpV2SignDeviceApprovalRequest = {
      ownerUserUuid: params.ownerUserUuid,
      approvingDeviceUuid: params.approvingDeviceUuid,
      approvingDeviceStatus: "active",
      keyEpochId: params.keyEpochId,
      newDeviceUuid: params.newDeviceUuid,
      newDeviceKeyId: params.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url: params.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url: params.newDeviceSigningMlDsa65PublicKeyBase64Url,
    };
    const signature = await commands.signDeviceApproval(signRequest);

    const posted = await api.postApproval({
      keyEpochId: params.keyEpochId,
      deviceUuid: params.newDeviceUuid,
      approvingDeviceUuid: params.approvingDeviceUuid,
      approvalSignatureBase64Url: signature.approvalSignatureBase64Url,
      approvalMlDsa65SignatureBase64Url: signature.approvalMlDsa65SignatureBase64Url,
      newDeviceKeyId: params.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url: params.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url: params.newDeviceSigningMlDsa65PublicKeyBase64Url,
    });
    if (posted.ok) {
      return {
        kind: "approved",
        deviceUuid: posted.deviceUuid,
        approvalToken: posted.trustedDeviceApprovalToken,
        approvalTokenExpiresAt: posted.trustedDeviceApprovalTokenExpiresAt,
      };
    }
    if (posted.code === FSCP_V2_APPROVE_CODES.signatureInvalid) {
      return { kind: "signature-invalid", code: posted.code };
    }
    if (posted.code === FSCP_V2_APPROVE_CODES.bundleRevisionConflict) {
      return { kind: "conflict", code: posted.code };
    }
    if (posted.code === FSCP_V2_APPROVE_CODES.notAllowedInAccountState) {
      return { kind: "account-state", code: posted.code };
    }
    return { kind: "rejected", stage: "approve", status: posted.status, code: posted.code };
  };

  return { approve };
}
