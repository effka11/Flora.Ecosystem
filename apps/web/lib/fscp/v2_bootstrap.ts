/**
 * Web flow of the first v2 primary epoch (`FCS2-5a`, web slice 20e).
 *
 * The Rust facade owns the whole bootstrap: it seals the pending body into the store, POSTs it
 * through the installed host transport and classifies the §16 refusal into the closed outcome.
 * This module only maps the account FSM onto the request, injects the ids, the timestamps and the
 * random salt/nonce, installs the transport and finishes the store (`persist`) once the exchange
 * has settled.
 *
 * No key material is derived here: the salt and the nonce are the only random bytes, and the
 * passphrase travels to Rust inside the request and nowhere else. A throw from `bootstrapEpoch`
 * propagates as is — the kernel has already persisted the pending body, so this layer must not
 * persist again and must not turn the failure into an outcome.
 */

import {
  type FscpV2BootstrapAccountState,
  type FscpV2BootstrapOutcome,
  type FscpV2BootstrapRequest,
  type FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import { msgGetE2EState, type MsgE2EState } from "../messaging_api";
import { createWebFscpTransport } from "./transport";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import { getV2Facade } from "./v2_facade";

/** Argon2id salt length of the first-epoch backup (`fscp_v2.md` §3.5). */
const BOOTSTRAP_SALT_BYTES = 16;

/** XChaCha20-Poly1305 nonce length of the first-epoch backup (`fscp_v2.md` §3.5). */
const BOOTSTRAP_NONCE_BYTES = 24;

/**
 * The account FSM state does not allow a first-epoch bootstrap.
 *
 * `recovering` continues through unlock-complete, `rotating` and `frozen` are closed to this flow;
 * the code literal is frozen so a caller can branch on it.
 */
export class V2BootstrapFlowError extends Error {
  readonly code: "unsupported-state";

  constructor() {
    super("FSCP v2 epoch bootstrap is not available in this account state.");
    this.name = "V2BootstrapFlowError";
    this.code = "unsupported-state";
  }
}

/**
 * Map the server account FSM onto the bootstrap request state.
 *
 * Only the four states that may create a new primary epoch are accepted; every other state —
 * including a value newer than {@link MsgE2EState} — is a closed {@link V2BootstrapFlowError}.
 */
export function mapV2BootstrapAccountState(
  state: MsgE2EState["state"],
): FscpV2BootstrapAccountState {
  switch (state) {
    case "not_initialized":
      return "notInitialized";
    case "locked":
      return "locked";
    case "active_new_epoch":
      return "activeNewEpoch";
    case "active":
      return "active";
    case "recovering":
    case "rotating":
    case "frozen":
      throw new V2BootstrapFlowError();
    default:
      // Defensive: a state added to the server enum has no bootstrap mapping yet.
      throw new V2BootstrapFlowError();
  }
}

/** What the caller knows about the new epoch before the exchange. */
export type V2BootstrapParams = Readonly<{
  /** Owner account the facade is bound to. */
  ownerUserUuid: string;
  /** Backup passphrase; product flows pass the account password. Stays in the request body. */
  passphrase: string;
  /** Explicit UI confirmation of the data-loss message (§3.5). */
  uxConfirmationId: string;
  /** Genesis device of the new epoch. */
  deviceUuid: string;
  /** Fresh account-recovery session for `locked`/`activeNewEpoch`; `null` when not required. */
  accountRecoverySessionId?: string | null;
  /** Fresh step-up token for `active`; `null` when not required. */
  stepUpToken?: string | null;
  /** New primary epoch; defaults to a fresh UUID. */
  newKeyEpochId?: string;
  /** Signed pre-key id of the genesis device; defaults to a fresh UUID. */
  signedPreKeyId?: string;
  /** One-time pre-key ids of the genesis device; defaults to an empty pool. */
  oneTimePreKeyIds?: string[];
  /** `backupKeyId` of the new record; defaults to a fresh UUID. */
  backupKeyId?: string;
  /** Caller-generated idempotency key; defaults to a fresh UUID. */
  idempotencyKey?: string;
  /** 16-byte base64url salt; defaults to WebCrypto random bytes. */
  saltBase64Url?: string;
  /** 24-byte base64url nonce; defaults to WebCrypto random bytes. */
  nonceBase64Url?: string;
  /** `createdAt` of the new record; defaults to {@link V2BootstrapDeps.nowIso}. */
  createdAt?: string;
  /** `updatedAt` of this write; defaults to {@link V2BootstrapDeps.nowIso}. */
  updatedAt?: string;
}>;

/** Injectable seams of the flow; production uses the live facade, state read and clock. */
export type V2BootstrapDeps = Readonly<{
  /** Server account state source; defaults to {@link msgGetE2EState}. */
  readState?: () => Promise<MsgE2EState>;
  /** Per-owner facade source; defaults to {@link getV2Facade}. */
  getFacade?: (ownerUserUuid: string) => Promise<FscpV2Facade>;
  /** Timestamp source; defaults to the current instant. */
  nowIso?: () => string;
  /** UUID source for the ids the caller did not supply; defaults to `crypto.randomUUID`. */
  newUuid?: () => string;
  /** Unpadded base64url random bytes for the salt/nonce; defaults to WebCrypto. */
  randomBytesBase64Url?: (length: number) => string;
}>;

/** Unpadded base64url of `bytes`; the only byte-to-text step of the flow. */
function toBase64Url(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

/** `length` cryptographically random bytes as unpadded base64url. */
function webCryptoRandomBytesBase64Url(length: number): string {
  const bytes = new Uint8Array(length);
  crypto.getRandomValues(bytes);
  return toBase64Url(bytes);
}

/** Build the closed fifteen-key request; an absent optional is `null`. */
function buildBootstrapRequest(
  params: V2BootstrapParams,
  accountState: FscpV2BootstrapAccountState,
  deps: V2BootstrapDeps,
): FscpV2BootstrapRequest {
  const newUuid = deps.newUuid ?? (() => crypto.randomUUID());
  const nowIso = deps.nowIso ?? (() => new Date().toISOString());
  const randomBytes = deps.randomBytesBase64Url ?? webCryptoRandomBytesBase64Url;

  return {
    accountState,
    newKeyEpochId: params.newKeyEpochId ?? newUuid(),
    idempotencyKey: params.idempotencyKey ?? newUuid(),
    uxConfirmationId: params.uxConfirmationId,
    accountRecoverySessionId: params.accountRecoverySessionId ?? null,
    stepUpToken: params.stepUpToken ?? null,
    deviceUuid: params.deviceUuid,
    signedPreKeyId: params.signedPreKeyId ?? newUuid(),
    oneTimePreKeyIds: [...(params.oneTimePreKeyIds ?? [])],
    passphrase: params.passphrase,
    saltBase64Url: params.saltBase64Url ?? randomBytes(BOOTSTRAP_SALT_BYTES),
    nonceBase64Url: params.nonceBase64Url ?? randomBytes(BOOTSTRAP_NONCE_BYTES),
    backupKeyId: params.backupKeyId ?? newUuid(),
    createdAt: params.createdAt ?? nowIso(),
    updatedAt: params.updatedAt ?? nowIso(),
  };
}

/**
 * Create the first v2 primary epoch for `params.ownerUserUuid`.
 *
 * Strict order: open the facade, install the web transport, read the account state, map it, build
 * the request, run the kernel bootstrap, then persist the settled store. The passphrase is only a
 * request field; no error, log or cause of this module carries it.
 */
export async function bootstrapV2Epoch(
  params: V2BootstrapParams,
  deps: V2BootstrapDeps = {},
): Promise<FscpV2BootstrapOutcome> {
  const facade = await (deps.getFacade ?? getV2Facade)(params.ownerUserUuid);
  facade.setTransport(createWebFscpTransport(undefined, { deviceUuid: getOrCreateV2DeviceUuid }));

  const state = await (deps.readState ?? msgGetE2EState)();
  const accountState = mapV2BootstrapAccountState(state.state);
  const request = buildBootstrapRequest(params, accountState, deps);

  const outcome = await facade.bootstrapEpoch(request);
  await facade.persist();
  return outcome;
}

/**
 * Drop a persisted bootstrap attempt of `ownerUserUuid` and persist the store.
 *
 * Used when the UI abandons the flow: no transport is installed and no account state is read,
 * because the kernel only clears its own pending body.
 */
export async function discardV2Bootstrap(
  ownerUserUuid: string,
  deps: V2BootstrapDeps = {},
): Promise<void> {
  const facade = await (deps.getFacade ?? getV2Facade)(ownerUserUuid);
  await facade.discardPendingBootstrap();
  await facade.persist();
}
