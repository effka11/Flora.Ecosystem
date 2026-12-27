/**
 * Wasm-backed FSCP facade, ABI v6: read/decrypt, send, sealed persistence, the FCS-2 replay gate
 * and safety number, the transport-free profile surface (including the origin-namespace clear),
 * the orchestration over the host transport seam, and the reviewer franking disclosure.
 *
 * `@flora/client-core/fscp` re-exported the TypeScript SoT and the browser artifact exposed no FSCP
 * export (`documents/plan/p6_3a_inventory.md` §4). This module is the thin typed wrapper over the
 * `flora-client-web` `fscp` profile: it loads the wasm module and forwards calls. Wire assembly,
 * decryption, signature verification, RKE unwrap, the safety-number hash, Argon2id and the at-rest
 * sealing all live in Rust; there is no TypeScript crypto and no TypeScript fallback in this path.
 *
 * # Transport seam
 *
 * [`FscpFacade.setTransport`] installs the one host callback the Rust orchestration calls for its
 * five server calls plus the epoch check. Rust names the operation and hands over a JSON request
 * string; the wrapper parses it into {@link FscpTransportRequest}, awaits the typed handler and
 * serializes the answer back. The origin, the path, the auth header, CSRF and the timeout belong to
 * the handler: no URL and no credential is ever passed to wasm. A handler must classify its own
 * failures (`network` / `deadline` / `protocol` or `{status}`); an exception it cannot classify is
 * answered as `protocol` and is never retried.
 *
 * [`FscpFacade.resolveMaterial`], [`FscpFacade.syncOnLogin`], [`FscpFacade.ensureKeyBackup`] and
 * [`FscpFacade.checkEpoch`] are the entries that use it. The first three return public status JSON
 * only — status, failure class, ids, public halves — and the material never leaves Rust;
 * `checkEpoch` returns the transport envelope of the answer so the caller can skip the check on an
 * unknown answer.
 *
 * # Transport-free slice
 *
 * From `profileLoad` down the facade works from the sealed profile store: the caller passes
 * `(ownerUserUuid, profileId)` and ids, Rust reads the profile and derives every key. `profilePersist`
 * and `importSessionState` accept a record the host already unsealed, and the two restore entries
 * write the store from an authenticated backup; no method returns key bytes, a key field or a raw
 * state blob. The backup entries seal on the create side and decrypt-then-persist on the restore
 * side, so the backup plaintext stays in Rust too.
 *
 * # Artifact
 *
 * The `fscp` artifact is served from `apps/web/public/flora-client/fscp/`, so the default URL is
 * `/flora-client/fscp/flora_client_web.js`. The profile subdirectory is deliberate: the `core`
 * artifact stays at `/flora-client/flora_client_web.js` untouched, and a facade can never load it by
 * accident. Build it with `tsx ./scripts/build_flora_client_wasm.ts fscp fcs2` (the FCS-2 surface
 * needs the crate's `fcs2` feature); `initFscpFacade` rejects an artifact that does not expose the
 * `fscp` exports or that was built without `fcs2`.
 *
 * # Errors
 *
 * Every fallible wasm entry throws a stable numeric code; the wrapper converts it to
 * [`FscpFacadeError`] with `code` set. The numbers are frozen and mirrored by
 * [`FSCP_FACADE_ERROR_CODES`] (source of truth: `FscpFacadeErrorCode` in
 * `flora_client_web/src/web/fscp_facade.rs`). Loading/ABI failures carry `code: null`.
 *
 * The user-facing text of a decrypt failure is [`FSCP_DECRYPT_ERROR_TEXT`]; Rust never returns it.
 *
 * # Sealed persistence
 *
 * [`FscpFacade.persistSessionState`] hands the caller's callback the sealed `ClientStateEnvelope`
 * JSON only: the profile record, the private keys and the DEK stay on the Rust/WebCrypto side. The
 * wrapper never reads that payload and stores nothing itself.
 *
 * # Franking review
 *
 * [`FscpFacade.reviewFrankingDisclosure`] moves the reviewer-side disclosure review into Rust: the
 * caller passes the frozen disclosure ciphertext and wraps, the `wrapTargets.ownItems` roster and
 * the report scope; Rust matches the stored profile's agreement key, unwraps the report content key
 * and returns the blocks with the verdict. No agreement private key crosses the boundary.
 *
 * # FCS-2 gate
 *
 * [`FscpReplayGate`] is the replay/freshness store of the gated read: a call is refused without it,
 * an exact duplicate returns the stored plaintext without decrypting, and a position-only duplicate
 * returns no plaintext. The gated entry is not on any production read path yet — wiring the v2
 * envelope parse and the send path belongs to `FCS2-5a`.
 *
 * # FCS-2 safety number
 *
 * [`FscpFacade.safetyNumberV2`] hashes both `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` identity
 * pairs (`fscp_v2.md` §9) and returns 128 lowercase hex characters. It is compiled into the
 * artifact only with `fcs2`. A web device publishes `previewKey: null` and has no preview-key
 * surface here (D28/D39); `plaintextPreview` only renders the text of a plaintext it is given.
 */

import {
  FRANKING_REVIEW_MAX_BLOCKS,
  type FrankingReviewedBlock,
  type FrankingReviewerMissingField,
  type FrankingReviewerResult,
  type FrankingReviewerVerdict,
} from "../contracts/franking.js";
import { FSCP_DECRYPT_ERROR_TEXT } from "./decrypt_text.js";

/**
 * Exact user-facing text of every decrypt-class failure (`fscp_v2.md` §16).
 *
 * The canonical copy lives in `./decrypt_text.ts` so portable UI helpers (chat list previews)
 * can use it without loading this wasm facade module. Call {@link fscpDecryptErrorText} instead
 * of comparing against this string, so a non-decrypt code is never shown as a decrypt failure.
 */
export { FSCP_DECRYPT_ERROR_TEXT };

/** ABI version the wrappers understand (`fscp_abi_version` in the Rust facade). */
export const FSCP_FACADE_ABI_VERSION = 6;

/** Stable numeric failure codes thrown by the Rust facade. */
export const FSCP_FACADE_ERROR_CODES = Object.freeze({
  /** The serialized session state is not a decodable profile record. */
  invalidSessionState: 1,
  /** The sealed envelope (or the profile record) could not be serialized. */
  sessionStateSerialization: 2,
  /** The wire does not start with `fscp1:`. */
  notFscpWire: 3,
  /** The wire is not `fscp1:base64url(JSON)` with a `recipients` array. */
  malformedEnvelope: 4,
  /** The envelope carries no signing key (downgrade to unsigned legacy). */
  signatureMissing: 5,
  /** The detached Ed25519 signature did not verify. */
  signatureInvalid: 6,
  /** No RKE row is addressed to the viewing user. */
  noRecipientEntry: 7,
  /** The recipient key envelope did not unwrap (key mismatch or tampering). */
  rkeUnwrapFailed: 8,
  /** The message body AEAD did not decrypt (key/AAD mismatch or tampering). */
  bodyDecryptFailed: 9,
  /** The decrypted body is not a valid message plaintext. */
  malformedPlaintext: 10,
  /** The envelope sender does not match the expected sender context. */
  senderMismatch: 11,
  /** A safety-number identity key is not 32 bytes of unpadded base64url. */
  invalidSafetyNumberInput: 12,
  /** A build input is not a UUID, a 32-byte agreement key or a non-empty timestamp. */
  invalidEnvelopeInput: 13,
  /** The imported material carries no usable Ed25519 signing seed. */
  signingKeyUnavailable: 14,
  /** The kernel refused to assemble the wire (entropy, RKE or serialization). */
  envelopeBuildFailed: 15,
  /** The sealed writer could not run (IndexedDB, WebCrypto or envelope format). */
  sealedStateUnavailable: 16,
  /** The stored sealed profile does not authenticate for this owner: refuse, never overwrite. */
  foreignSealedState: 17,
  /** The gated read was called without a replay/freshness store. */
  replayStoreRequired: 18,
  /** A `messageUuid` is stored with different ratchet coordinates. */
  replayIdentityConflict: 19,
  /** The replay identity is not the expected five-field object. */
  invalidReplayIdentity: 20,
  /** The owner id is empty after normalisation. */
  invalidOwner: 21,
  /**
   * A v2 safety-number identity is not a UUID pair, a 32-byte Ed25519 key and a 1952-byte
   * ML-DSA-65 key, or both identities carry the same signing keys.
   */
  invalidSafetyNumberV2Input: 22,
  /** No sealed profile is stored for the owner in this origin namespace. */
  profileNotStored: 23,
  /** The backup payload JSON is not a parseable key or recovery backup payload. */
  invalidBackupPayload: 24,
  /**
   * Backup AEAD authentication failed: a wrong password/phrase or a tampered body, which the
   * design makes indistinguishable.
   */
  backupAuthFailed: 25,
  /** The payload authenticated but its structure, plaintext or epoch-set commitment is wrong. */
  backupMalformed: 26,
  /** Argon2id could not run with the payload's parameters on this device. */
  backupKdfFailed: 27,
  /** The kernel refused to build the sealed backup (entropy, KDF parameters, AEAD or JSON). */
  backupBuildFailed: 28,
  /** The platform entropy source failed. */
  randomUnavailable: 29,
  /** A group roster, an organizer state or an organizer revision violates its v1 contract. */
  invalidBuildInput: 30,
  /** The params JSON is not the expected camelCase object. */
  invalidParams: 31,
  /** The authenticated backup belongs to another account than the requested owner. */
  backupOwnerMismatch: 32,
  /**
   * The host never installed the transport (`setTransport`), or this artifact was built without
   * the `bindings` seam. Every transport-bound entry fails closed with it before it reads the
   * sealed store.
   */
  transportNotConfigured: 33,
  /**
   /** The host answered something that is not the frozen response envelope (non-JSON text, a
   * missing `ok`, an unknown error name, a status outside `u16`) or threw/rejected instead of
   * answering.
   */
  transportResponseInvalid: 34,
  /** The orchestration reported a hard failure the caller must handle (a publish, an ensure or a
   * retry-pending transport error, or a malformed server key), not a soft status.
   */
  orchestrationFailed: 35,
  /**
   * No `ownItems` entry matches this profile's agreement key, or no disclosure wrap is addressed to
   * the matched device: the report cannot be reviewed on this device.
   */
  frankingNoDeviceWrap: 36,
  /**
   * The franking review params are not the expected camelCase object, or the server franking public
   * key is not 32 bytes of canonical base64url.
   */
  invalidFrankingInput: 37,
  /**
   * The own disclosure wrap did not unwrap for this profile, or the disclosure did not open for the
   * recovered report key.
   */
  frankingReviewFailed: 38,
} as const);

/** Union of the known stable codes; a newer wasm build may report a number outside it. */
export type FscpFacadeErrorCode =
  (typeof FSCP_FACADE_ERROR_CODES)[keyof typeof FSCP_FACADE_ERROR_CODES];

/**
 * Facade codes that are a decrypt-class failure.
 *
 * The read path rejects the wire before or during decryption and the user can do nothing but see
 * the canonical text (`fscp_v2.md` §16: v1 wire, unknown suite, missing key, signature mismatch and
 * a ratchet failure all end there). Build, sealed-storage, replay-store, owner and safety-number
 * codes keep their typed flows and are absent here.
 */
export const FSCP_DECRYPT_ERROR_CODES: readonly number[] = Object.freeze([
  FSCP_FACADE_ERROR_CODES.notFscpWire,
  FSCP_FACADE_ERROR_CODES.malformedEnvelope,
  FSCP_FACADE_ERROR_CODES.signatureMissing,
  FSCP_FACADE_ERROR_CODES.signatureInvalid,
  FSCP_FACADE_ERROR_CODES.noRecipientEntry,
  FSCP_FACADE_ERROR_CODES.rkeUnwrapFailed,
  FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
  FSCP_FACADE_ERROR_CODES.malformedPlaintext,
  FSCP_FACADE_ERROR_CODES.senderMismatch,
]);

/**
 * UI text for a facade failure, or `null` when the code belongs to a typed flow.
 *
 * `null` covers a load/ABI failure (`code: null`), a build/storage/replay/owner/safety-number code
 * and any code newer than this wrapper; those flows own their own messaging.
 */
export function fscpDecryptErrorText(code: number | null | undefined): string | null {
  if (typeof code !== "number") return null;
  return FSCP_DECRYPT_ERROR_CODES.includes(code) ? FSCP_DECRYPT_ERROR_TEXT : null;
}

/** Numeric replay verdicts (`FSCP_REPLAY_VERDICT_*` in the Rust facade). */
export const FSCP_REPLAY_VERDICTS = Object.freeze({
  /** Not seen before: decrypt and record. */
  fresh: 0,
  /** Exact duplicate: return the stored plaintext, decrypt nothing. */
  exactStoredReplay: 1,
  /** Position already consumed without a stored result: drop silently. */
  duplicateWithoutStoredResult: 2,
} as const);

/** Union of the known replay verdicts. */
export type FscpReplayVerdictCode =
  (typeof FSCP_REPLAY_VERDICTS)[keyof typeof FSCP_REPLAY_VERDICTS];

/** Verdict name carried in the gated result JSON of the Rust facade. */
export type FscpReplayVerdictName =
  | "fresh"
  | "exact_stored_replay"
  | "duplicate_without_stored_result";

/** Facade failure: a stable numeric `code`, or `null` for a load/ABI failure. */
export class FscpFacadeError extends Error {
  /** Numeric code from the wasm facade, or `null` when the module itself refused to load. */
  readonly code: number | null;

  constructor(message: string, code: number | null) {
    super(message);
    this.name = "FscpFacadeError";
    this.code = code;
  }
}

/**
 * Plaintext root shape returned by the open entries (`FscpMessagePlaintext`, camelCase).
 *
 * The facade validates only the root; block shapes stay the FSCP plaintext model owned by the
 * protocol, not by this wrapper.
 */
export type FscpOpenedPlaintext = Readonly<{
  type: string;
  version: number;
  blocks: readonly unknown[];
  clientCreatedAt?: string;
  replyTo?: unknown;
}>;

/**
 * Both duplicate keys of one inbound wire (`fscp_v2.md` §5.3/§6.5).
 *
 * The gate is keyed by `(senderDeviceUuid, messageUuid)` and `(sessionId, dhPublic, ratchetN)`; the
 * wrapper serializes this object, the Rust facade validates and canonicalises it.
 */
export type FscpReplayIdentity = Readonly<{
  senderDeviceUuid: string;
  messageUuid: string;
  sessionId: string;
  /** Ratchet DH public key of this device's recipient entry, unpadded base64url (32 bytes). */
  dhPublicBase64Url: string;
  ratchetN: number;
}>;

/** Result of a gated read: the verdict and, for a fresh or stored wire, the plaintext. */
export type FscpGatedPlaintext = Readonly<{
  verdict: FscpReplayVerdictName;
  verdictCode: FscpReplayVerdictCode;
  plaintext: FscpOpenedPlaintext | null;
}>;

/**
 * Opaque in-memory session state.
 *
 * The value is the wasm-bindgen handle: key material lives in Rust, JavaScript sees methods and no
 * fields. The input blob is the `FscpProfileRecord` JSON the host holds for the read path; nothing
 * serializes it back — the only state that leaves the handle is a sealed envelope.
 */
export type FscpSessionState = {
  /**
   * Open one DM envelope addressed to the viewer and check the expected sender.
   *
   * `expectedSenderUserUuid` is required; `expectedSenderDeviceUuid` is checked when present.
   * Returns the plaintext JSON.
   */
  openDmEnvelope(
    wire: string,
    viewerUserUuid: string,
    expectedSenderUserUuid: string,
    expectedSenderDeviceUuid?: string,
    allowUnsignedLegacy?: boolean,
  ): string;
  /**
   * Build a signed v1 DM wire from this state.
   *
   * `receiverAgreementPublicKeyBase64Url` is the receiver's published X25519 agreement key; the
   * three trailing ids fall back to `crypto.randomUUID()` / `new Date().toISOString()` in
   * {@link FscpFacade.buildDmEnvelope}.
   */
  buildDmEnvelope(
    senderUserUuid: string,
    receiverUserUuid: string,
    receiverAgreementPublicKeyBase64Url: string,
    body: string,
    messageUuid: string,
    messageKeyId: string,
    createdAt: string,
  ): string;
  /** Seal the profile and hand the callback the sealed envelope JSON. Resolves with the revision. */
  persistSessionState(
    ownerUserUuid: string,
    profileId: string,
    onSealed: (sealedEnvelopeJson: string) => void,
  ): Promise<number>;
  /** Gated read: consult `gate` before decrypting. See {@link FscpReplayGate.openDmEnvelope}. */
  openDmEnvelopeGated(
    wire: string,
    viewerUserUuid: string,
    expectedSenderUserUuid: string,
    expectedSenderDeviceUuid: string | undefined,
    allowUnsignedLegacy: boolean,
    replayIdentityJson: string,
    gate: FscpWasmReplayGate,
  ): string;
  /** Release the wasm-side handle (wasm-bindgen `free`). */
  free(): void;
};

/**
 * Replay/freshness store of the gated read.
 *
 * `openDmEnvelope` refuses to decrypt without it, returns the stored plaintext for an exact
 * duplicate and drops a position-only duplicate. The store is in memory; durable verdicts are part
 * of the `FCS2-5a` wiring.
 */
export type FscpReplayGate = {
  /** Gated read of one DM: the gate is consulted before any decrypt. */
  openDmEnvelope(params: GatedOpenDmEnvelopeParams): FscpGatedPlaintext;
  /** Verdict of one identity; a pure read that never mutates the store. */
  checkReplay(identity: FscpReplayIdentity): FscpReplayVerdictCode;
  /** Stored plaintext of an exact replay, or `null` when nothing is stored. */
  storedPlaintext(identity: FscpReplayIdentity): FscpOpenedPlaintext | null;
  /** Mark `(sessionId, dhPublic, ratchetN)` consumed without storing a plaintext. */
  recordRatchetPosition(identity: FscpReplayIdentity): void;
  /** Mutation counter: bumped by a record, never by a duplicate read. */
  version(): number;
  /** Release the wasm-side handle (wasm-bindgen `free`). */
  free(): void;
};

/** Raw wasm-bindgen handle behind {@link FscpReplayGate} (not part of the public face). */
export type FscpWasmReplayGate = {
  checkReplay(replayIdentityJson: string): number;
  storedPlaintext(replayIdentityJson: string): string | null | undefined;
  recordRatchetPosition(replayIdentityJson: string): void;
  version(): number;
  free(): void;
};

/** Parameters of {@link FscpFacade.openDmEnvelope}. */
export type OpenDmEnvelopeParams = {
  /** State imported by {@link FscpFacade.importSessionState}. */
  state: FscpSessionState;
  /** `fscp1:` wire of the incoming DM. */
  wire: string;
  /** Authenticated viewer whose recipient row selects the RKE. */
  viewerUserUuid: string;
  /** Sender pinned by the caller; a different envelope sender fails with `senderMismatch`. */
  expectedSenderUserUuid: string;
  /** Optional sender device pin. */
  expectedSenderDeviceUuid?: string;
  /** Read pre-signing archives; defaults to `false` (downgrade protection). */
  allowUnsignedLegacy?: boolean;
};

/** Parameters of {@link FscpReplayGate.openDmEnvelope}. */
export type GatedOpenDmEnvelopeParams = OpenDmEnvelopeParams & {
  /** Replay identity of this wire; the gate refuses to run without it. */
  replayIdentity: FscpReplayIdentity;
};

/** Parameters of {@link FscpFacade.buildDmEnvelope}. */
export type BuildDmEnvelopeParams = {
  /** State imported by {@link FscpFacade.importSessionState}. */
  state: FscpSessionState;
  /** Sender of the wire; the state signs for it. */
  senderUserUuid: string;
  /** Receiver of the wire. */
  receiverUserUuid: string;
  /** Receiver's published X25519 agreement public key, unpadded base64url. */
  receiverAgreementPublicKeyBase64Url: string;
  /** Plaintext body (one text block). */
  body: string;
  /** Message UUID; defaults to a fresh `crypto.randomUUID()`. */
  messageUuid?: string;
  /** Message-key id; defaults to a fresh `crypto.randomUUID()`. */
  messageKeyId?: string;
  /** RFC3339 UTC timestamp; defaults to `new Date().toISOString()`. */
  createdAt?: string;
};

/** Parameters of {@link FscpFacade.persistSessionState}. */
export type PersistSessionStateParams = {
  /** State imported by {@link FscpFacade.importSessionState}. */
  state: FscpSessionState;
  /** Account whose profile is sealed (the AAD account id of the envelope). */
  ownerUserUuid: string;
  /** Origin namespace of the sealed profile store (`messaging.<host>.v1`). */
  profileId: string;
  /**
   * Receives the sealed envelope JSON. The payload is ciphertext plus a header: it carries no key
   * material, and the callback owns whatever store it writes to.
   */
  onSealed: (sealedEnvelopeJson: string) => void;
};

/** Parameters of {@link FscpFacade.safetyNumber}. */
export type SafetyNumberParams = {
  keyEpochId: string;
  conversationUuid: string;
  /** Ed25519 epoch account identity public key of participant A, unpadded base64url. */
  identityPublicKeyA: string;
  /** Ed25519 epoch account identity public key of participant B, unpadded base64url. */
  identityPublicKeyB: string;
};

/**
 * One participant of the v2 safety number (`fscp_v2.md` §9).
 *
 * The epoch identity used in this 1:1 session travels with its own keys, so the two participants
 * may carry different `keyEpochId` values and still compute the same number.
 */
export type SafetyNumberV2Identity = {
  /** Account `userUuid`. */
  userUuid: string;
  /** Epoch identity used in this session. */
  keyEpochId: string;
  /** Account identity Ed25519 public key, unpadded base64url (32 bytes). */
  ed25519PublicKey: string;
  /** Account identity ML-DSA-65 public key, unpadded base64url (1952 bytes). */
  mlDsa65PublicKey: string;
};

/** Parameters of {@link FscpFacade.safetyNumberV2}. */
export type SafetyNumberV2Params = {
  /** Conversation the 1:1 session belongs to. */
  conversationUuid: string;
  /** First participant identity; the argument order does not affect the number. */
  first: SafetyNumberV2Identity;
  /** Second participant identity. */
  second: SafetyNumberV2Identity;
};

/** Account and origin namespace every store-backed facade entry carries. */
export type FscpProfileRef = {
  /** Account whose sealed profile is used; normalised by the facade. */
  ownerUserUuid: string;
  /** Origin namespace of the sealed store (`messaging.<host>.v1`). */
  profileId: string;
};

/**
 * Public summary of one stored profile.
 *
 * Ids and public halves only: the profile record and every private key stay in Rust.
 * `deviceKeyId` is the server device id the profile is bound to, or `null` for a profile that was
 * never registered; `hasDeviceHalves` reports whether the profile carries a device keypair that
 * differs from the epoch halves.
 */
export type FscpProfileSummary = Readonly<{
  ownerUserUuid: string;
  deviceKeyId: string | null;
  keyEpochId: string;
  agreementPublicKeyBase64Url: string;
  deviceAgreementPublicKeyBase64Url: string;
  signingPublicKeyBase64Url: string;
  deviceSigningPublicKeyBase64Url: string;
  hasDeviceHalves: boolean;
}>;

/** Parameters of {@link FscpFacade.profilePersist}. */
export type FscpProfilePersistParams = FscpProfileRef & {
  /** Serialized `FscpProfileRecord`; the facade validates it before sealing anything. */
  recordJson: string;
};

/** Result of {@link FscpFacade.profilePersist}: the revision the store wrote. */
export type FscpProfilePersistResult = Readonly<{ revision: number }>;

/** Argon2id cost override of a backup payload. */
export type FscpBackupKdfOverrides = Readonly<{
  memoryKiB?: number;
  iterations?: number;
}>;

/** KDF parameters carried by a sealed backup payload. */
export type FscpBackupKdfParams = Readonly<{
  name: string;
  memoryKiB: number;
  iterations: number;
  parallelism: number;
  saltBase64Url: string;
}>;

/** AEAD parameters carried by a sealed backup payload. */
export type FscpBackupAead = Readonly<{ name: string; nonceBase64Url: string }>;

/** Sealed password backup (`KeyBackupPayload`): ciphertext and a public header only. */
export type FscpKeyBackupPayload = Readonly<{
  version: number;
  backupRevision: number;
  backupKeyId: string;
  userUuid: string;
  primaryKeyEpochId: string;
  epochSetRevision: number;
  epochSetHashBase64Url: string;
  kdf: FscpBackupKdfParams;
  aead: FscpBackupAead;
  ciphertextBase64Url: string;
}>;

/** Sealed recovery-phrase backup (`RecoveryBackupPayload`). */
export type FscpRecoveryBackupPayload = Readonly<{
  version: number;
  recoveryRevision: number;
  recoveryKeyId: string;
  userUuid: string;
  primaryKeyEpochId: string;
  epochSetRevision: number;
  epochSetHashBase64Url: string;
  wordlist: Readonly<{ id: string; wordsCount: number }>;
  kdf: FscpBackupKdfParams;
  aead: FscpBackupAead;
  ciphertextBase64Url: string;
}>;

/** Status of one epoch of a decrypted backup. */
export type FscpKeyEpochStatus = "active" | "locked" | "recovered" | "retired";

/**
 * Public projection of the bootstrap backup plaintext of the stored profile.
 *
 * The projection carries the epoch ids, the status, the epoch account identity public key and the
 * conversation-backup count. The two private halves stay in Rust, which is why a backup is built by
 * {@link FscpFacade.createKeyBackup} rather than from this value.
 */
export type FscpBootstrapPlaintextSummary = Readonly<{
  primaryKeyEpochId: string;
  keyEpochs: readonly Readonly<{
    keyEpochId: string;
    status: FscpKeyEpochStatus;
    epochAccountIdentityPublicKeyBase64Url: string;
    conversationKeyBackupCount: number;
  }>[];
}>;

/** Parameters of {@link FscpFacade.createKeyBackup}. */
export type CreateFscpKeyBackupParams = FscpProfileRef & {
  password: string;
  /** Monotonically increasing revision; pass 1 for the first backup. */
  backupRevision: number;
  epochSetRevision: number;
  /** Stable uuid of this backup key, generated and persisted by the caller. */
  backupKeyId: string;
  kdf?: FscpBackupKdfOverrides;
};

/** Parameters of {@link FscpFacade.restoreKeyBackup}. */
export type RestoreFscpKeyBackupParams = FscpProfileRef & {
  /** Sealed backup payload, as stored on the server. */
  payload: FscpKeyBackupPayload;
  password: string;
};

/** Result of a restore: the public profile summary plus the revision the sealed store wrote. */
export type FscpProfileRestoreResult = Readonly<FscpProfileSummary & { revision: number }>;

/** Parameters of {@link FscpFacade.createRecoveryBackup}. */
export type CreateFscpRecoveryBackupParams = FscpProfileRef & {
  /** The 12-word phrase, joined with spaces. */
  recoveryPhrase: string;
  recoveryRevision: number;
  epochSetRevision: number;
  /** Stable uuid of this recovery key, generated and persisted by the caller. */
  recoveryKeyId: string;
  wordlistId?: string;
  wordsCount?: number;
  kdf?: FscpBackupKdfOverrides;
};

/** Parameters of {@link FscpFacade.restoreRecoveryBackup}. */
export type RestoreFscpRecoveryBackupParams = FscpProfileRef & {
  /** Sealed backup payload, as stored on the server. */
  payload: FscpRecoveryBackupPayload;
  recoveryPhrase: string;
};

/** Raw plaintext object a message may carry instead of a text body (blocks, reply, media). */
export type FscpMessagePayload = Readonly<Record<string, unknown>>;

/** Parameters of {@link FscpFacade.buildDmWire}. */
export type BuildFscpDmWireParams = FscpProfileRef & {
  senderUserUuid: string;
  receiverUserUuid: string;
  /** Receiver's published X25519 agreement public key, unpadded base64url. */
  receiverAgreementPublicKeyBase64Url: string;
  /** One text block; exactly one of `messageBody` and `messagePayload` must be set. */
  messageBody?: string;
  /** Raw plaintext object; exactly one of `messageBody` and `messagePayload` must be set. */
  messagePayload?: FscpMessagePayload;
  messageUuid: string;
  messageKeyId: string;
  /** RFC3339 UTC timestamp; the facade reads no ambient clock. */
  createdAt: string;
};

/** One recipient of a group wire: the member and its agreement public key. */
export type FscpGroupRecipientRef = Readonly<{
  userUuid: string;
  agreementPublicKeyBase64Url: string;
}>;

/** Parameters of {@link FscpFacade.buildGroupWire}. */
export type BuildFscpGroupWireParams = FscpProfileRef & {
  /** Server-issued group conversation id (never derived from a user pair). */
  conversationUuid: string;
  senderUserUuid: string;
  /** Other active members; the sender always receives a self-copy row. */
  recipients: readonly FscpGroupRecipientRef[];
  /** One text block; exactly one of `messageBody` and `messagePayload` must be set. */
  messageBody?: string;
  /** Raw plaintext object; exactly one of `messageBody` and `messagePayload` must be set. */
  messagePayload?: FscpMessagePayload;
  messageUuid: string;
  messageKeyId: string;
  createdAt: string;
};

/** Parameters of {@link FscpFacade.openDmEnvelopeUnpinned}. */
export type OpenFscpDmUnpinnedParams = FscpProfileRef & {
  /** `fscp1:` wire of the incoming DM. */
  wire: string;
  /** Viewing account; the recipient row of this user selects the RKE. */
  viewerUserUuid: string;
  /** Read pre-signing archives; defaults to `false`. */
  allowUnsignedLegacy?: boolean;
};

/** Parsed `fscp1:` envelope of an opened DM (public fields only). */
export type FscpDmEnvelopeWire = Readonly<{
  version: number;
  messageUuid: string;
  conversationUuid: string;
  keyEpochId: string;
  senderUserUuid: string;
  senderDeviceUuid: string;
  messageKeyId: string;
  createdAt: string;
  ciphertextBase64Url: string;
  aead: Readonly<{ name: string; nonceBase64Url: string }>;
  recipients: readonly unknown[];
  senderSigningPublicKeyBase64Url?: string;
  frankTagBase64Url?: string;
  senderSignatureBase64Url?: string;
}>;

/**
 * Result of {@link FscpFacade.openDmEnvelopeUnpinned}.
 *
 * The entry has no sender pin and exists for the chat-list preview; thread rendering and the
 * plaintext warm-up use the pinned `openDmEnvelope`, which rejects a sender the caller did not
 * expect.
 */
export type FscpUnpinnedDm = Readonly<{
  plaintext: FscpOpenedPlaintext;
  envelope: FscpDmEnvelopeWire;
}>;

/** Parameters of {@link FscpFacade.openGroupWire}. */
export type OpenFscpGroupWireParams = FscpProfileRef & {
  wire: string;
  viewerUserUuid: string;
};

/** Result of {@link FscpFacade.openGroupWire}: the plaintext plus the signed envelope metadata. */
export type FscpGroupOpenedMessage = Readonly<{
  plaintext: FscpOpenedPlaintext;
  conversationUuid: string;
  messageUuid: string;
  senderUserUuid: string;
  createdAt: string;
}>;

/** Decrypted FSCP-ORG v1 state (`chat-organizer`). */
export type FscpOrganizerState = Readonly<{
  type: string;
  version: number;
  entities: readonly Readonly<{
    id: string;
    kind: "folder" | "group";
    label: string;
    icon?: string;
    avatarUri?: string | null;
    memberPeerUuids: readonly string[];
    memberConversationUuids: readonly string[];
    createdAtMs: number;
  }>[];
  archivedByPeer: Readonly<Record<string, boolean>>;
  mutedByPeer: Readonly<Record<string, boolean>>;
  archivedByConversation: Readonly<Record<string, boolean>>;
  mutedByConversation: Readonly<Record<string, boolean>>;
  clientUpdatedAt: string;
}>;

/** Parameters of {@link FscpFacade.buildOrganizerWire}. */
export type BuildFscpOrganizerWireParams = FscpProfileRef & {
  /** Caller-assigned revision, normally `current + 1`; at least 1. */
  revision: number;
  /** Raw organizer state; the kernel normalises it before sealing. */
  state: FscpOrganizerState;
  /** `updatedAt` bound by the body AAD and the signature; the facade reads no ambient clock. */
  updatedAt: string;
  /** Instant in milliseconds for the normalisation fallback. */
  nowMs: number;
};

/** Parameters of {@link FscpFacade.openOrganizerWire}. */
export type OpenFscpOrganizerWireParams = FscpProfileRef & {
  wire: string;
  /** `createdAtMs` default for a state that omits it. */
  createdAtMs: number;
  /** `clientUpdatedAt` default for a state that omits it. */
  clientUpdatedAt: string;
};

/** Result of {@link FscpFacade.openOrganizerWire}. */
export type FscpOrganizerOpenedState = Readonly<{
  state: FscpOrganizerState;
  revision: number;
  updatedAt: string;
}>;

/** Operation names of the host transport seam (`FscpTransportOperation` in the Rust facade). */
export type FscpTransportOp =
  | "getE2eState"
  | "getKeyBackup"
  | "putMyE2ePublicKey"
  | "putKeyBackup"
  | "tryGetUserE2ePublicKey"
  | "checkEpoch"
  | "postEpochs";

/**
 * One request of the host transport handler.
 *
 * Rust names the operation and, for `tryGetUserE2ePublicKey`, the normalised account; the host maps
 * it to its own URL and auth. `payload` is the JSON body the host must send unchanged.
 */
export type FscpTransportRequest =
  | Readonly<{ op: "getE2eState" }>
  | Readonly<{ op: "getKeyBackup" }>
  | Readonly<{ op: "putMyE2ePublicKey"; payload: unknown }>
  | Readonly<{ op: "putKeyBackup"; payload: unknown }>
  | Readonly<{ op: "tryGetUserE2ePublicKey"; ownerUserUuid: string }>
  | Readonly<{ op: "checkEpoch"; payload: unknown }>
  | Readonly<{ op: "postEpochs"; payload: unknown }>;

/** The transport-level failure names a host may report. */
export type FscpTransportFailureName = "network" | "deadline" | "protocol";

/**
 * One answer of the host transport handler.
 *
 * A non-2xx HTTP status is a normal answer: report it as `{ok: false, error: {status}}` and Rust
 * classifies `404`/`409`/`5xx` itself. Anything else is `network`, `deadline` or `protocol`.
 */
export type FscpTransportResponse =
  | Readonly<{ ok: true; body: unknown }>
  | Readonly<{ ok: false; error: FscpTransportFailureName }>
  | Readonly<{ ok: false; error: Readonly<{ status: number }> }>;

/**
 * The host callback `setTransport` installs.
 *
 * It receives the typed request (never a Rust object, a pointer or a URL) and resolves with the
 * answer. Throwing is allowed but classified as `protocol`: a host that knows its failure mapped
 * it to `network` / `deadline` already.
 */
export type FscpTransportHandler = (
  request: FscpTransportRequest,
) => Promise<FscpTransportResponse>;

/** Frozen resolve status vocabulary (`FscpBootstrapStatus`). */
export type FscpBootstrapStatusName =
  | "ready"
  | "not_initialized"
  | "needs_restore"
  | "wrong_password"
  | "backup_not_found"
  | "key_mismatch"
  | "orphan_local_profile"
  | "registration_pending"
  | "transient_error";

/** Frozen failure-class vocabulary (`FscpTransportFailureClass`). */
export type FscpTransportFailureClassName =
  | "transient"
  | "wrong_password"
  | "not_found"
  | "permanent";

/** Operation the server still owes after a non-`ready` resolve (`FscpPendingOperation`). */
export type FscpPendingOperationName = "publish" | "sync_device_uuid";

/** Frozen "backup was not written" vocabulary (`FscpBackupSkipReason`). */
export type FscpBackupSkipReasonName =
  | "not_ready"
  | "locked_or_frozen"
  | "unchanged"
  | "no_password"
  | "conflict"
  | "upload_error"
  | "not_authenticated"
  | "pubkey_mismatch"
  | "self_check_failed"
  | "malformed"
  | "kdf_failed"
  | "transient_error";

/**
 * Public projection of one resolve or login-sync bootstrap.
 *
 * Ids and public halves only: no private key, no profile record and no state blob. The four
 * material fields are present only while `hasLocalMaterial` is true, and `read` is present only on
 * the resolve projection (the login sync returns no read snapshot). `reason` is the server step
 * still owed (`publish` / `sync_device_uuid`).
 */
export type FscpBootstrapProjection = Readonly<{
  status: FscpBootstrapStatusName;
  reason?: FscpPendingOperationName;
  failureClass?: FscpTransportFailureClassName;
  hasLocalMaterial: boolean;
  deviceKeyId?: string | null;
  keyEpochId?: string;
  agreementPublicKeyBase64Url?: string;
  signingPublicKeyBase64Url?: string;
  backupRevision?: number;
  read?: Readonly<{ e2eState: boolean; backup: boolean }>;
}>;

/** Result of {@link FscpFacade.syncOnLogin}. */
export type FscpSyncOnLoginResult = Readonly<{
  bootstrap: FscpBootstrapProjection;
  backupUploaded: boolean;
  skipReason?: FscpBackupSkipReasonName;
}>;

/** Result of {@link FscpFacade.ensureKeyBackup}. */
export type FscpEnsureKeyBackupResult = Readonly<{
  uploaded: boolean;
  skipReason?: FscpBackupSkipReasonName;
}>;

/** Parameters of {@link FscpFacade.resolveMaterial}. */
export type FscpResolveMaterialParams = FscpProfileRef &
  Readonly<{
    /** Account password, when the caller has one; absent means "cannot restore yet". */
    accountPassword?: string;
    /** Mobile: adopt the backup when the local keys are stale (web passes `false`). */
    preferBackupOverLocal?: boolean;
    /** Mobile login: always restore from the password backup, ignoring local storage. */
    forceRestoreFromBackupOnLogin?: boolean;
  }>;

/** Parameters of {@link FscpFacade.syncOnLogin}. */
export type FscpSyncOnLoginParams = FscpProfileRef &
  Readonly<{
    accountPassword?: string;
    /** Publish the local key on `key_mismatch`; the Rust default is `true`. */
    autoPublishOnMismatch?: boolean;
    preferBackupOverLocal?: boolean;
    forceRestoreFromBackupOnLogin?: boolean;
    /** Restore-only logins never push the backup. */
    skipKeyBackupUpload?: boolean;
    /** `true` only where the password was just proven current (after login / at registration). */
    authoritativeOverwrite?: boolean;
  }>;

/** Parameters of {@link FscpFacade.ensureKeyBackup}. */
export type FscpEnsureKeyBackupParams = FscpProfileRef &
  Readonly<{
    accountPassword?: string;
    /**
     * Pass `true` only where the password was just proven current (right after login or at
     * registration). A live session or an inline unlock leaves it false so a newer backup read as
     * unreadable is never overwritten (`e2e_security.md` §570).
     */
    authoritativeOverwrite?: boolean;
  }>;

/** Parameters of {@link FscpFacade.checkEpoch}. */
export type FscpEpochCheckParams = FscpProfileRef & Readonly<{ payload: unknown }>;

/**
 * Answer of {@link FscpFacade.checkEpoch}: the transport envelope, losslessly.
 *
 * The success answer carries the server body; a transport failure carries the host's own
 * classification, because "unknown" is a reason to skip the epoch comparison rather than an error
 * the caller can repair.
 */
export type FscpEpochCheckResponse = FscpTransportResponse;

/** One disclosure wrap as `GET .../disclosure` returns it. */
export type FscpFrankingReviewWrap = Readonly<{
  deviceUuid: string;
  wrappedKey: string;
}>;

/** One entry of `wrapTargets.ownItems` of `GET .../server-key`. */
export type FscpFrankingReviewOwnItem = Readonly<{
  deviceUuid: string;
  agreementPublicKeyBase64Url: string;
}>;

/** Parameters of {@link FscpFacade.reviewFrankingDisclosure}. */
export type FscpReviewFrankingDisclosureParams = FscpProfileRef &
  Readonly<{
    /** `persistedMessageUuid` of the report (from report meta, not the disclosure DTO). */
    persistedMessageUuid: string;
    /** Reviewer account id the wrap AAD is scoped to. */
    viewerUserUuid: string;
    /** `disclosureCiphertext` of `GET .../disclosure`. */
    disclosureCiphertext: string;
    /** `wraps` of the same disclosure response. */
    wraps: readonly FscpFrankingReviewWrap[];
    /** `wrapTargets.ownItems` of `GET .../server-key`. */
    ownItems: readonly FscpFrankingReviewOwnItem[];
    /** `publicKeyBase64Url` of `GET .../server-key`. */
    serverFrankingPublicKeyBase64Url: string;
  }>;

/** Typed FSCP facade over one instantiated wasm module. */
export type FscpFacade = {
  /** ABI version reported by the module (already checked against {@link FSCP_FACADE_ABI_VERSION}). */
  fscpAbiVersion(): number;
  /** Parse the serialized state into an opaque handle. */
  importSessionState(serialized: string): FscpSessionState;
  /** Open one DM envelope; returns the plaintext. */
  openDmEnvelope(params: OpenDmEnvelopeParams): FscpOpenedPlaintext;
  /** Build a signed v1 DM wire from the state. */
  buildDmEnvelope(params: BuildDmEnvelopeParams): string;
  /** Seal the profile and hand the callback the sealed envelope JSON. Resolves with the revision. */
  persistSessionState(params: PersistSessionStateParams): Promise<number>;
  /** Fresh replay/freshness store for the gated read. */
  createReplayGate(): FscpReplayGate;
  /** Safety number v1: lowercase hex SHA-256, participant order independent. */
  safetyNumber(params: SafetyNumberParams): string;
  /**
   * Safety number v2 (`fcs2`): lowercase hex SHA-512, 128 characters, both identity/epoch pairs.
   *
   * The artifact must be the `fscp,fcs2` build; a `fscp`-only artifact is rejected by
   * {@link initFscpFacade} before this method can be reached.
   */
  safetyNumberV2(params: SafetyNumberV2Params): string;

  /** Public summary of the stored profile, or `null` when this origin never stored one. */
  profileLoad(params: FscpProfileRef): Promise<FscpProfileSummary | null>;
  /**
   * Validate one profile record and seal it into the store.
   *
   * A corrupt or foreign record fails closed and nothing is written; the resolved revision is the
   * one the sealed envelope carries.
   */
  profilePersist(params: FscpProfilePersistParams): Promise<FscpProfilePersistResult>;
  /** Clear the stored profile of one owner; an empty owner is a silent no-op. */
  profileClear(params: FscpProfileRef): Promise<void>;
  /**
   * Drop every sealed profile of one origin namespace.
   *
   * The namespace is per origin while a sealed profile is AAD-bound to its owner: after an account
   * switch the previous document is unreadable, so the client clears it and migrates its own vault
   * record again. Same-origin only: the sealed store is in the origin's IndexedDB, so this is not
   * an authorization gate (`documents/known/security.md` `fscp-web-clear-exports`).
   */
  profileClearAll(params: Readonly<{ profileId: string }>): Promise<void>;
  /** Seal the stored profile into a password backup; Rust reads the material. */
  createKeyBackup(params: CreateFscpKeyBackupParams): Promise<FscpKeyBackupPayload>;
  /**
   * Decrypt a password backup and restore it into the sealed store.
   *
   * The payload is authenticated before the store is written, so a wrong password leaves the
   * stored profile exactly as it was. The key material never leaves Rust: the result is the public
   * summary plus the revision.
   */
  restoreKeyBackup(params: RestoreFscpKeyBackupParams): Promise<FscpProfileRestoreResult>;
  /** Public projection of the bootstrap backup plaintext of the stored profile. */
  bootstrapKeyBackupPlaintext(params: FscpProfileRef): Promise<FscpBootstrapPlaintextSummary>;
  /** Seal the stored profile into a recovery-phrase backup; Rust reads the material. */
  createRecoveryBackup(params: CreateFscpRecoveryBackupParams): Promise<FscpRecoveryBackupPayload>;
  /** Decrypt a recovery backup and restore it into the sealed store; same guarantees as the password restore. */
  restoreRecoveryBackup(
    params: RestoreFscpRecoveryBackupParams,
  ): Promise<FscpProfileRestoreResult>;
  /** Generate one 12-word recovery phrase from the platform entropy source. */
  recoveryPhraseGenerate(): string;
  /** Normalise a recovery phrase (trim, lowercase, single spaces). */
  recoveryPhraseNormalize(input: string): string;
  /**
   * `validateRecoveryPhrase` parity: `null` when the phrase is well-formed, otherwise the exact UI
   * message for the first problem.
   */
  recoveryPhraseValidate(input: string): string | null;
  /**
   * Build a signed v1 DM wire from the stored profile.
   *
   * Exactly one of `messageBody` and `messagePayload` must be set, and `senderUserUuid` must be the
   * stored owner (Rust signs with the owner's material). A text-only call produces the same wire
   * as {@link FscpSessionState.buildDmEnvelope}, without the caller ever holding the key.
   */
  buildDmWire(params: BuildFscpDmWireParams): Promise<string>;
  /**
   * Open one DM wire without a sender pin, for the chat-list preview.
   *
   * Thread rendering and the plaintext warm-up must keep the pinned `openDmEnvelope`, which rejects
   * a sender the caller did not expect.
   */
  openDmEnvelopeUnpinned(params: OpenFscpDmUnpinnedParams): Promise<FscpUnpinnedDm>;
  /** Build one signed `fscpg1:` group wire from the stored profile; `senderUserUuid` must be the owner. */
  buildGroupWire(params: BuildFscpGroupWireParams): Promise<string>;
  /** Open one `fscpg1:` group wire addressed to the viewer. */
  openGroupWire(params: OpenFscpGroupWireParams): Promise<FscpGroupOpenedMessage>;
  /** Whether the payload is a `fscpg1:` group wire. */
  isGroupWire(payload: string | null | undefined): boolean;
  /** Build one signed `fscporg1:` organizer wire from the stored profile. */
  buildOrganizerWire(params: BuildFscpOrganizerWireParams): Promise<string>;
  /** Open one `fscporg1:` organizer wire owned by the account. */
  openOrganizerWire(params: OpenFscpOrganizerWireParams): Promise<FscpOrganizerOpenedState>;
  /** Whether the payload is a `fscporg1:` organizer wire. */
  isOrganizerWire(payload: string | null | undefined): boolean;
  /** Preview text of one message plaintext (`plaintextToPreview`). */
  plaintextPreview(plaintext: FscpOpenedPlaintext | FscpMessagePayload): string;
  /** `conversationUuid` of the 1:1 conversation of two users, in either order. */
  dmConversationUuid(ownerUserUuid: string, peerUserUuid: string): string;
  /** Whether the payload is a `fscp1:` DM wire. */
  isDmWire(payload: string | null | undefined): boolean;

  /**
   * Install the host transport callback the orchestration entries call.
   *
   * Required before {@link FscpFacade.resolveMaterial}, {@link FscpFacade.syncOnLogin},
   * {@link FscpFacade.ensureKeyBackup} or {@link FscpFacade.checkEpoch}; without it they fail
   * closed with {@link FSCP_FACADE_ERROR_CODES.transportNotConfigured}. Call it once at app start.
   */
  setTransport(handler: FscpTransportHandler): void;
  /**
   * Decide what this device should do about the account's E2E keys.
   *
   * Runs the full resolve in Rust over the sealed store and the host transport; the material stays
   * in Rust and only the public projection is returned.
   */
  resolveMaterial(params: FscpResolveMaterialParams): Promise<FscpBootstrapProjection>;
  /** Resolve the device material, then heal or create the server password backup. */
  syncOnLogin(params: FscpSyncOnLoginParams): Promise<FscpSyncOnLoginResult>;
  /** Create or heal the server password backup from the material stored on this device. */
  ensureKeyBackup(params: FscpEnsureKeyBackupParams): Promise<FscpEnsureKeyBackupResult>;
  /** `POST` the FSCP epoch check and return the transport envelope of the answer. */
  checkEpoch(params: FscpEpochCheckParams): Promise<FscpEpochCheckResponse>;
  /**
   * Review one franking disclosure for this profile's own device.
   *
   * The caller passes the frozen disclosure ciphertext and wraps, the server key's
   * `wrapTargets.ownItems` roster and the report scope; Rust matches the stored profile's
   * agreement key, unwraps the report content key and returns the blocks with the verdict. The
   * agreement private key never leaves Rust.
   */
  reviewFrankingDisclosure(
    params: FscpReviewFrankingDisclosureParams,
  ): Promise<FrankingReviewerResult>;
};

/**
 * The subset of the generated `FscpV2Handle` wasm-bindgen class the v2 wrapper calls.
 *
 * Names are the Rust `js_name` of the handle methods; see
 * `flora_client_web/src/web/fscp_v2_facade.rs` (mod `wasm`). Requests and answers are JSON
 * strings; the wrapper owns their closed camelCase shape.
 */
export type FscpWasmV2Handle = {
  free(): void;
  is_durable(): boolean;
  persist(): Promise<void>;
  ensure_material(specJson: string): string;
  device_bundle(): string;
  /** The §3.2 pending bundle of the stored device with its full one-time pre-key pool. */
  pending_device_bundle(): string;
  /** The §3.2 active bundle of the stored device with its full one-time pre-key pool. */
  active_device_bundle(): string;
  /** Open and atomically apply one verified §10.4 D2D recovery envelope. */
  apply_d2d_envelope(requestJson: string): string;
  establish_outbound(
    bundleJson: string,
    recipientOneTimePreKeyId?: string | null,
  ): Promise<string>;
  establish_inbound(requestJson: string): Promise<string>;
  send_dm(requestJson: string): Promise<string>;
  receive_dm(requestJson: string): Promise<string>;
  /**
   * D54 checked receive: opens one DM like {@link receive_dm} and also answers the sender
   * account-identity verdict, key-change warning and verified-state reset flags.
   */
  receive_dm_checked(requestJson: string): Promise<string>;
  /**
   * Read-only preview receive: decrypts one DM without persisting anything — no replay consumption,
   * no session advance and no TOFU identity anchor. The rendered thread must use
   * {@link receive_dm_checked}, which is the single durable accept.
   */
  receive_dm_preview(requestJson: string): Promise<string>;
  retry_pending_send(
    messageUuid: string,
    outcome: string,
    regeneratedMessageUuid: string,
  ): Promise<string>;
  /** Create the first v2 primary epoch; answers the closed bootstrap outcome JSON. */
  bootstrap_epoch(requestJson: string): Promise<string>;
  /** Drop a persisted bootstrap attempt without touching the local history. */
  bootstrap_discard(): Promise<void>;
  /** Restore the account key backup with the account password. */
  restore_key_backup(requestJson: string): Promise<string>;
  /** Re-seal the server key backup under a new passphrase. */
  rotate_key_backup_passphrase(requestJson: string): Promise<string>;
  /**
   * Plaintext this device persisted when it sent `messageUuid`, or `null` when it holds none.
   *
   * The sender is not a recipient of its own send (`fscp_v2.md` §6.3), so a reload cannot decrypt
   * its own wire; the store keeps the local copy instead. The Rust answer is `Option<String>`, so
   * `None` may cross as `undefined`.
   */
  own_plaintext(messageUuid: string): Promise<string | null>;
  /** Same lookup keyed by the wire prefix the caller holds (Rust truncates the wire itself). */
  own_plaintext_for_wire(wire: string): Promise<string | null>;
  /** Sign the §3.4 approval of a new device; answers the closed approve-device JSON. */
  approve_device(requestJson: string): string;
  /** Sign one canonical per-request device proof; answers the closed proof JSON. */
  sign_device_proof(method: string, path_and_query: string): string;
  /** Prepare the D2D target bundle and fingerprint; answers the closed target JSON. */
  prepare_d2d_target(requestJson: string): Promise<string>;
  /** Send a D2D recovery request; answers the `DeviceToDeviceRecoveryEnvelopeV2` JSON. */
  send_d2d_recovery(requestJson: string): Promise<string>;
};

/**
 * The subset of the generated wasm-bindgen glue this facade calls.
 *
 * Names are the Rust export names (`fscp_*`) and the `js_name` of the handle methods; see
 * `flora_client_web/src/web/fscp_facade.rs`.
 */
export type FscpWasmGlue = {
  /** wasm-bindgen `--target web` initializer. */
  default(input?: unknown): Promise<unknown>;
  fscp_abi_version(): number;
  fscp_import_session_state(serialized: string): FscpSessionState;
  fscp_open_dm_envelope(
    wire: string,
    sessionState: string,
    viewerUserUuid: string,
    expectedSenderUserUuid: string,
    expectedSenderDeviceUuid?: string,
    allowUnsignedLegacy?: boolean,
  ): string;
  fscp_safety_number(
    keyEpochId: string,
    conversationUuid: string,
    identityPublicKeyA: string,
    identityPublicKeyB: string,
  ): string;
  /**
   * Safety number v2, nine scalars in ABI order: the conversation id, then the first identity
   * (`userUuid`, `keyEpochId`, Ed25519, ML-DSA-65) and the second one. Present only in the
   * `fscp,fcs2` artifact.
   */
  fscp_safety_number_v2(
    conversationUuid: string,
    userUuidA: string,
    keyEpochIdA: string,
    ed25519PublicKeyA: string,
    mlDsa65PublicKeyA: string,
    userUuidB: string,
    keyEpochIdB: string,
    ed25519PublicKeyB: string,
    mlDsa65PublicKeyB: string,
  ): string;
  /**
   * Remove the durable `fscp.v2` envelope of the origin namespace. Used after a durable open for
   * another account failed; present only in the `fscp,fcs2` artifact. Same-origin only, not an
   * authorization gate (`documents/known/security.md` `fscp-web-clear-exports`).
   */
  fscp_v2_store_clear(profileId: string): Promise<void>;
  /** Fresh replay/freshness store for the gated read. */
  fscp_replay_gate_new(): FscpWasmReplayGate;
  fscp_profile_load(paramsJson: string): Promise<string | null>;
  fscp_profile_persist(paramsJson: string): Promise<string>;
  fscp_profile_clear(paramsJson: string): Promise<void>;
  fscp_profile_clear_all(paramsJson: string): Promise<void>;
  fscp_create_key_backup(paramsJson: string): Promise<string>;
  fscp_restore_key_backup(paramsJson: string): Promise<string>;
  fscp_bootstrap_key_backup_plaintext(paramsJson: string): Promise<string>;
  fscp_create_recovery_backup(paramsJson: string): Promise<string>;
  fscp_restore_recovery_backup(paramsJson: string): Promise<string>;
  fscp_recovery_phrase_generate(): string;
  fscp_recovery_phrase_normalize(input: string): string;
  fscp_recovery_phrase_validate(input: string): string | null | undefined;
  fscp_build_dm_envelope(paramsJson: string): Promise<string>;
  fscp_open_dm_envelope_unpinned(paramsJson: string): Promise<string>;
  fscp_build_group_envelope(paramsJson: string): Promise<string>;
  fscp_open_group_envelope(paramsJson: string): Promise<string>;
  fscp_is_group_wire(payload?: string | null): boolean;
  fscp_build_organizer_envelope(paramsJson: string): Promise<string>;
  fscp_open_organizer_envelope(paramsJson: string): Promise<string>;
  fscp_is_organizer_wire(payload?: string | null): boolean;
  fscp_plaintext_preview(plaintextJson: string): string;
  fscp_dm_conversation_uuid(ownerUserUuid: string, peerUserUuid: string): string;
  fscp_is_dm_wire(payload?: string | null): boolean;
  /** Install the host transport callback (`fscp_transport_set`, `bindings` profile only). */
  fscp_transport_set(callback: (requestJson: string) => Promise<string>): void;
  fscp_resolve_material(paramsJson: string): Promise<string>;
  fscp_sync_on_login(paramsJson: string): Promise<string>;
  fscp_ensure_key_backup(paramsJson: string): Promise<string>;
  fscp_check_epoch(paramsJson: string): Promise<string>;
  /** Reviewer-side franking disclosure: own wrap selection and verdict from the stored profile. */
  fscp_review_franking_disclosure(paramsJson: string): Promise<string>;
  FscpSessionState: unknown;
  FscpReplayGate: unknown;
  /**
   * The `fcs2` handle class, present only in an artifact built with the `fcs2` feature.
   *
   * `new` is realm-local and `open` restores the durable sealed envelope; absent from a build
   * without `fcs2`. {@link assertFscpWasmGlue} does not require it, so v1-only artifacts still
   * load; the v2 factory rejects a glue without it.
   */
  FscpV2Handle?: {
    new (ownerUserUuid: string): FscpWasmV2Handle;
    open(profileId: string, ownerUserUuid: string): Promise<FscpWasmV2Handle>;
  };
};

/**
 * Static artifact path: `apps/web/public/flora-client/fscp/flora_client_web.js`.
 *
 * The `fscp` profile lives in its own directory so the default `core` artifact keeps its path and
 * bytes; a facade pointed at the `core` artifact fails `assertFscpWasmGlue`.
 */
export const FSCP_WASM_MODULE_PATH = "/flora-client/fscp/flora_client_web.js";

/** Options of {@link initFscpFacade}. */
export type InitFscpFacadeOptions = {
  /** Artifact URL; defaults to {@link FSCP_WASM_MODULE_PATH}. */
  modulePath?: string;
  /** Loader override (tests, a bundler-specific import); defaults to {@link loadFscpWasm}. */
  loadModule?: (modulePath: string) => Promise<FscpWasmGlue>;
};

/** Load and initialize the wasm glue. `webpackIgnore` keeps the URL out of the bundle. */
export async function loadFscpWasm(
  modulePath: string = FSCP_WASM_MODULE_PATH,
): Promise<FscpWasmGlue> {
  const module: unknown = await import(/* webpackIgnore: true */ modulePath);
  const glue = assertFscpWasmGlue(module);
  await glue.default();
  return glue;
}

/** Instantiate the artifact and return the typed facade. */
export async function initFscpFacade(options: InitFscpFacadeOptions = {}): Promise<FscpFacade> {
  const modulePath = options.modulePath ?? FSCP_WASM_MODULE_PATH;
  const loaded: unknown = await (options.loadModule ?? loadFscpWasm)(modulePath);
  const glue = assertFscpWasmGlue(loaded);
  const abi = guarded(() => glue.fscp_abi_version());
  if (abi !== FSCP_FACADE_ABI_VERSION) {
    throw new FscpFacadeError(
      `flora-client-web: unsupported FSCP facade ABI ${abi}; expected ${FSCP_FACADE_ABI_VERSION}`,
      null,
    );
  }
  return createFacade(glue);
}

/** Run a synchronous wasm call and normalize its failure. */
function guarded<T>(call: () => T): T {
  try {
    return call();
  } catch (error) {
    throw toFacadeError(error);
  }
}

/** Run an asynchronous wasm call and normalize its failure. */
async function guardedAsync<T>(call: () => Promise<T>): Promise<T> {
  try {
    return await call();
  } catch (error) {
    throw toFacadeError(error);
  }
}

/** Bridge the raw gate handle to the typed interface. */
function createGate(raw: FscpWasmReplayGate): FscpReplayGate {
  return {
    openDmEnvelope: (params) => {
      if (!params.replayIdentity) {
        throw new FscpFacadeError(
          "FSCP gate: a replay identity is required",
          FSCP_FACADE_ERROR_CODES.replayStoreRequired,
        );
      }
      return guarded(() =>
        parseGatedPlaintext(
          params.state.openDmEnvelopeGated(
            params.wire,
            params.viewerUserUuid,
            params.expectedSenderUserUuid,
            params.expectedSenderDeviceUuid,
            params.allowUnsignedLegacy ?? false,
            JSON.stringify(params.replayIdentity),
            raw,
          ),
        ),
      );
    },
    checkReplay: (identity) =>
      guarded(() => toVerdictCode(raw.checkReplay(JSON.stringify(identity)))),
    storedPlaintext: (identity) => {
      const stored = guarded(() => raw.storedPlaintext(JSON.stringify(identity)));
      if (stored === null || stored === undefined) return null;
      return guarded(() => parsePlaintext(stored));
    },
    recordRatchetPosition: (identity) =>
      guarded(() => raw.recordRatchetPosition(JSON.stringify(identity))),
    version: () => guarded(() => raw.version()),
    free: () => guarded(() => raw.free()),
  };
}

function createFacade(glue: FscpWasmGlue): FscpFacade {
  return {
    fscpAbiVersion: () => guarded(() => glue.fscp_abi_version()),
    importSessionState: (serialized) =>
      guarded(() => glue.fscp_import_session_state(serialized)),
    openDmEnvelope: (params) =>
      guarded(() =>
        parsePlaintext(
          params.state.openDmEnvelope(
            params.wire,
            params.viewerUserUuid,
            params.expectedSenderUserUuid,
            params.expectedSenderDeviceUuid,
            params.allowUnsignedLegacy ?? false,
          ),
        ),
      ),
    buildDmEnvelope: (params) =>
      guarded(() => {
        const wire = params.state.buildDmEnvelope(
          params.senderUserUuid,
          params.receiverUserUuid,
          params.receiverAgreementPublicKeyBase64Url,
          params.body,
          params.messageUuid ?? crypto.randomUUID(),
          params.messageKeyId ?? crypto.randomUUID(),
          params.createdAt ?? new Date().toISOString(),
        );
        if (!wire.startsWith("fscp1:")) {
          throw new FscpFacadeError(
            "FSCP facade returned a wire that is not fscp1",
            FSCP_FACADE_ERROR_CODES.notFscpWire,
          );
        }
        return wire;
      }),
    persistSessionState: (params) =>
      guardedAsync(() =>
        params.state.persistSessionState(
          params.ownerUserUuid,
          params.profileId,
          params.onSealed,
        ),
      ),
    createReplayGate: () => guarded(() => createGate(glue.fscp_replay_gate_new())),
    safetyNumber: (params) =>
      guarded(() =>
        glue.fscp_safety_number(
          params.keyEpochId,
          params.conversationUuid,
          params.identityPublicKeyA,
          params.identityPublicKeyB,
        ),
      ),
    safetyNumberV2: (params) =>
      guarded(() =>
        glue.fscp_safety_number_v2(
          params.conversationUuid,
          params.first.userUuid,
          params.first.keyEpochId,
          params.first.ed25519PublicKey,
          params.first.mlDsa65PublicKey,
          params.second.userUuid,
          params.second.keyEpochId,
          params.second.ed25519PublicKey,
          params.second.mlDsa65PublicKey,
        ),
      ),
    profileLoad: (params) =>
      guardedAsync(async () => {
        const raw = await glue.fscp_profile_load(JSON.stringify(params));
        return raw === null || raw === undefined ? null : parseProfileSummary(raw);
      }),
    profilePersist: (params) =>
      guardedAsync(async () =>
        parsePersistResult(await glue.fscp_profile_persist(JSON.stringify(params))),
      ),
    profileClear: (params) =>
      guardedAsync(async () => {
        await glue.fscp_profile_clear(JSON.stringify(params));
      }),
    profileClearAll: (params) =>
      guardedAsync(async () => {
        await glue.fscp_profile_clear_all(JSON.stringify(params));
      }),
    createKeyBackup: (params) =>
      guardedAsync(async () =>
        parseKeyBackupPayload(await glue.fscp_create_key_backup(JSON.stringify(params))),
      ),
    restoreKeyBackup: (params) =>
      guardedAsync(async () =>
        parseRestoreResult(
          await glue.fscp_restore_key_backup(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              payloadJson: JSON.stringify(params.payload),
              password: params.password,
            }),
          ),
        ),
      ),
    bootstrapKeyBackupPlaintext: (params) =>
      guardedAsync(async () =>
        parseBootstrapSummary(
          await glue.fscp_bootstrap_key_backup_plaintext(JSON.stringify(params)),
        ),
      ),
    createRecoveryBackup: (params) =>
      guardedAsync(async () =>
        parseRecoveryBackupPayload(
          await glue.fscp_create_recovery_backup(JSON.stringify(params)),
        ),
      ),
    restoreRecoveryBackup: (params) =>
      guardedAsync(async () =>
        parseRestoreResult(
          await glue.fscp_restore_recovery_backup(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              payloadJson: JSON.stringify(params.payload),
              recoveryPhrase: params.recoveryPhrase,
            }),
          ),
        ),
      ),
    recoveryPhraseGenerate: () => guarded(() => glue.fscp_recovery_phrase_generate()),
    recoveryPhraseNormalize: (input) =>
      guarded(() => glue.fscp_recovery_phrase_normalize(input)),
    recoveryPhraseValidate: (input) =>
      guarded(() => {
        const verdict = glue.fscp_recovery_phrase_validate(input);
        return verdict === null || verdict === undefined ? null : verdict;
      }),
    buildDmWire: (params) =>
      guardedAsync(async () => {
        const wire = await glue.fscp_build_dm_envelope(JSON.stringify(params));
        if (!wire.startsWith("fscp1:")) {
          throw new FscpFacadeError(
            "FSCP facade returned a wire that is not fscp1",
            FSCP_FACADE_ERROR_CODES.notFscpWire,
          );
        }
        return wire;
      }),
    openDmEnvelopeUnpinned: (params) =>
      guardedAsync(async () =>
        parseUnpinnedDm(await glue.fscp_open_dm_envelope_unpinned(JSON.stringify(params))),
      ),
    buildGroupWire: (params) =>
      guardedAsync(async () => {
        const wire = await glue.fscp_build_group_envelope(JSON.stringify(params));
        if (!wire.startsWith("fscpg1:")) {
          throw new FscpFacadeError(
            "FSCP facade returned a wire that is not fscpg1",
            FSCP_FACADE_ERROR_CODES.notFscpWire,
          );
        }
        return wire;
      }),
    openGroupWire: (params) =>
      guardedAsync(async () => parseGroupOpened(await glue.fscp_open_group_envelope(JSON.stringify(params)))),
    isGroupWire: (payload) => guarded(() => glue.fscp_is_group_wire(payload ?? null)),
    buildOrganizerWire: (params) =>
      guardedAsync(async () => {
        const wire = await glue.fscp_build_organizer_envelope(JSON.stringify(params));
        if (!wire.startsWith("fscporg1:")) {
          throw new FscpFacadeError(
            "FSCP facade returned a wire that is not fscporg1",
            FSCP_FACADE_ERROR_CODES.notFscpWire,
          );
        }
        return wire;
      }),
    openOrganizerWire: (params) =>
      guardedAsync(async () =>
        parseOrganizerOpened(await glue.fscp_open_organizer_envelope(JSON.stringify(params))),
      ),
    isOrganizerWire: (payload) => guarded(() => glue.fscp_is_organizer_wire(payload ?? null)),
    plaintextPreview: (plaintext) =>
      guarded(() => glue.fscp_plaintext_preview(JSON.stringify(plaintext))),
    dmConversationUuid: (ownerUserUuid, peerUserUuid) =>
      guarded(() => glue.fscp_dm_conversation_uuid(ownerUserUuid, peerUserUuid)),
    isDmWire: (payload) => guarded(() => glue.fscp_is_dm_wire(payload ?? null)),
    setTransport: (handler) => guarded(() => installFscpTransport(glue, handler)),
    resolveMaterial: (params) =>
      guardedAsync(async () =>
        parseBootstrapProjection(
          await glue.fscp_resolve_material(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              accountPassword: params.accountPassword,
              preferBackupOverLocal: params.preferBackupOverLocal,
              forceRestoreFromBackupOnLogin: params.forceRestoreFromBackupOnLogin,
            }),
          ),
        ),
      ),
    syncOnLogin: (params) =>
      guardedAsync(async () =>
        parseSyncOnLoginResult(
          await glue.fscp_sync_on_login(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              accountPassword: params.accountPassword,
              autoPublishOnMismatch: params.autoPublishOnMismatch,
              preferBackupOverLocal: params.preferBackupOverLocal,
              forceRestoreFromBackupOnLogin: params.forceRestoreFromBackupOnLogin,
              skipKeyBackupUpload: params.skipKeyBackupUpload,
              authoritativeOverwrite: params.authoritativeOverwrite,
            }),
          ),
        ),
      ),
    ensureKeyBackup: (params) =>
      guardedAsync(async () =>
        parseEnsureKeyBackupResult(
          await glue.fscp_ensure_key_backup(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              accountPassword: params.accountPassword,
              authoritativeOverwrite: params.authoritativeOverwrite,
            }),
          ),
        ),
      ),
    checkEpoch: (params) =>
      guardedAsync(async () =>
        parseEpochCheckResponse(
          await glue.fscp_check_epoch(
            JSON.stringify({
              ownerUserUuid: params.ownerUserUuid,
              profileId: params.profileId,
              payload: params.payload,
            }),
          ),
        ),
      ),
    reviewFrankingDisclosure: (params) =>
      guardedAsync(async () =>
        parseFrankingReviewResult(
          await glue.fscp_review_franking_disclosure(JSON.stringify(params)),
        ),
      ),
  };
}

/** Normalize anything the wasm boundary throws into {@link FscpFacadeError}. */
function toFacadeError(error: unknown): FscpFacadeError {
  if (error instanceof FscpFacadeError) return error;
  if (typeof error === "number" && Number.isInteger(error) && error > 0) {
    return new FscpFacadeError(`FSCP facade failed (code ${error})`, error);
  }
  // Raw wasm-bindgen/JS exception text is outside the frozen boundary: never forward it.
  return new FscpFacadeError("FSCP facade call failed", null);
}

/** Narrow a numeric replay verdict onto the frozen vocabulary. */
function toVerdictCode(value: number): FscpReplayVerdictCode {
  if (value === FSCP_REPLAY_VERDICTS.fresh) return FSCP_REPLAY_VERDICTS.fresh;
  if (value === FSCP_REPLAY_VERDICTS.exactStoredReplay) return FSCP_REPLAY_VERDICTS.exactStoredReplay;
  if (value === FSCP_REPLAY_VERDICTS.duplicateWithoutStoredResult) {
    return FSCP_REPLAY_VERDICTS.duplicateWithoutStoredResult;
  }
  throw new FscpFacadeError(`FSCP gate returned an unknown verdict ${value}`, null);
}

/** Names accepted in the gated result JSON, with their frozen codes. */
const REPLAY_VERDICT_CODES: Readonly<Record<FscpReplayVerdictName, FscpReplayVerdictCode>> =
  Object.freeze({
    fresh: FSCP_REPLAY_VERDICTS.fresh,
    exact_stored_replay: FSCP_REPLAY_VERDICTS.exactStoredReplay,
    duplicate_without_stored_result: FSCP_REPLAY_VERDICTS.duplicateWithoutStoredResult,
  });

/** Validate the root of the plaintext JSON; block shapes belong to the protocol model. */
function parsePlaintext(raw: string): FscpOpenedPlaintext {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FscpFacadeError(
      "FSCP facade returned non-JSON plaintext",
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
  }
  return parsePlaintextValue(value);
}

function parsePlaintextValue(value: unknown): FscpOpenedPlaintext {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FscpFacadeError(
      "FSCP facade returned a non-object plaintext",
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
  }
  const record = value as Record<string, unknown>;
  if (
    typeof record.type !== "string" ||
    typeof record.version !== "number" ||
    !Array.isArray(record.blocks)
  ) {
    throw new FscpFacadeError(
      "FSCP facade returned an unexpected plaintext shape",
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
  }
  return value as FscpOpenedPlaintext;
}

/** Validate the gated result JSON and keep the verdict paired with its frozen code. */
function parseGatedPlaintext(raw: string): FscpGatedPlaintext {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FscpFacadeError("FSCP gate returned non-JSON", null);
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FscpFacadeError("FSCP gate returned a non-object", null);
  }
  const record = value as Record<string, unknown>;
  const verdict = record.verdict;
  if (
    typeof verdict !== "string" ||
    !Object.prototype.hasOwnProperty.call(REPLAY_VERDICT_CODES, verdict)
  ) {
    throw new FscpFacadeError(`FSCP gate returned an unknown verdict ${String(verdict)}`, null);
  }
  const name = verdict as FscpReplayVerdictName;
  const code = REPLAY_VERDICT_CODES[name];
  if (record.verdictCode !== code) {
    throw new FscpFacadeError("FSCP gate verdict and code disagree", null);
  }
  const plaintext =
    record.plaintext === null || record.plaintext === undefined
      ? null
      : parsePlaintextValue(record.plaintext);
  return { verdict: name, verdictCode: code, plaintext };
}

/** Parse JSON returned by an entry; a non-JSON body is a facade failure. */
function parseJsonRecord(raw: string, what: string): Record<string, unknown> {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FscpFacadeError(`FSCP facade returned non-JSON ${what}`, null);
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FscpFacadeError(`FSCP facade returned a non-object ${what}`, null);
  }
  return value as Record<string, unknown>;
}

function requiredString(record: Record<string, unknown>, key: string, what: string): string {
  const value = record[key];
  if (typeof value !== "string") {
    throw new FscpFacadeError(`FSCP facade returned ${what} without ${key}`, null);
  }
  return value;
}

function requiredNumber(record: Record<string, unknown>, key: string, what: string): number {
  const value = record[key];
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new FscpFacadeError(`FSCP facade returned ${what} without ${key}`, null);
  }
  return value;
}

function requiredRecord(
  record: Record<string, unknown>,
  key: string,
  what: string,
): Record<string, unknown> {
  const value = record[key];
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FscpFacadeError(`FSCP facade returned ${what} without ${key}`, null);
  }
  return value as Record<string, unknown>;
}

function requiredArray(
  record: Record<string, unknown>,
  key: string,
  what: string,
): readonly unknown[] {
  const value = record[key];
  if (!Array.isArray(value)) {
    throw new FscpFacadeError(`FSCP facade returned ${what} without ${key}`, null);
  }
  return value;
}

function parsePersistResult(raw: string): FscpProfilePersistResult {
  const record = parseJsonRecord(raw, "persist result");
  return { revision: requiredNumber(record, "revision", "persist result") };
}

function parseProfileSummary(raw: string): FscpProfileSummary {
  return parseProfileSummaryRecord(parseJsonRecord(raw, "profile summary"));
}

function parseProfileSummaryRecord(record: Record<string, unknown>): FscpProfileSummary {
  const deviceKeyId = record.deviceKeyId;
  if (deviceKeyId !== null && typeof deviceKeyId !== "string") {
    throw new FscpFacadeError("FSCP facade returned an unexpected deviceKeyId", null);
  }
  const hasDeviceHalves = record.hasDeviceHalves;
  if (typeof hasDeviceHalves !== "boolean") {
    throw new FscpFacadeError("FSCP facade returned an unexpected hasDeviceHalves", null);
  }
  return {
    ownerUserUuid: requiredString(record, "ownerUserUuid", "profile summary"),
    deviceKeyId: deviceKeyId ?? null,
    keyEpochId: requiredString(record, "keyEpochId", "profile summary"),
    agreementPublicKeyBase64Url: requiredString(
      record,
      "agreementPublicKeyBase64Url",
      "profile summary",
    ),
    deviceAgreementPublicKeyBase64Url: requiredString(
      record,
      "deviceAgreementPublicKeyBase64Url",
      "profile summary",
    ),
    signingPublicKeyBase64Url: requiredString(record, "signingPublicKeyBase64Url", "profile summary"),
    deviceSigningPublicKeyBase64Url: requiredString(
      record,
      "deviceSigningPublicKeyBase64Url",
      "profile summary",
    ),
    hasDeviceHalves,
  };
}

/** Restore result: the public profile summary plus the revision the sealed store wrote. */
function parseRestoreResult(raw: string): FscpProfileRestoreResult {
  const what = "restore result";
  const record = parseJsonRecord(raw, what);
  return {
    ...parseProfileSummaryRecord(record),
    revision: requiredNumber(record, "revision", what),
  };
}

function parseKdfParams(record: Record<string, unknown>, what: string): FscpBackupKdfParams {
  const kdf = requiredRecord(record, "kdf", what);
  return {
    name: requiredString(kdf, "name", what),
    memoryKiB: requiredNumber(kdf, "memoryKiB", what),
    iterations: requiredNumber(kdf, "iterations", what),
    parallelism: requiredNumber(kdf, "parallelism", what),
    saltBase64Url: requiredString(kdf, "saltBase64Url", what),
  };
}

function parseBackupAead(record: Record<string, unknown>, what: string): FscpBackupAead {
  const aead = requiredRecord(record, "aead", what);
  return {
    name: requiredString(aead, "name", what),
    nonceBase64Url: requiredString(aead, "nonceBase64Url", what),
  };
}

function parseKeyBackupPayload(raw: string): FscpKeyBackupPayload {
  const what = "key backup payload";
  const record = parseJsonRecord(raw, what);
  return {
    version: requiredNumber(record, "version", what),
    backupRevision: requiredNumber(record, "backupRevision", what),
    backupKeyId: requiredString(record, "backupKeyId", what),
    userUuid: requiredString(record, "userUuid", what),
    primaryKeyEpochId: requiredString(record, "primaryKeyEpochId", what),
    epochSetRevision: requiredNumber(record, "epochSetRevision", what),
    epochSetHashBase64Url: requiredString(record, "epochSetHashBase64Url", what),
    kdf: parseKdfParams(record, what),
    aead: parseBackupAead(record, what),
    ciphertextBase64Url: requiredString(record, "ciphertextBase64Url", what),
  };
}

function parseRecoveryBackupPayload(raw: string): FscpRecoveryBackupPayload {
  const what = "recovery backup payload";
  const record = parseJsonRecord(raw, what);
  const wordlist = requiredRecord(record, "wordlist", what);
  return {
    version: requiredNumber(record, "version", what),
    recoveryRevision: requiredNumber(record, "recoveryRevision", what),
    recoveryKeyId: requiredString(record, "recoveryKeyId", what),
    userUuid: requiredString(record, "userUuid", what),
    primaryKeyEpochId: requiredString(record, "primaryKeyEpochId", what),
    epochSetRevision: requiredNumber(record, "epochSetRevision", what),
    epochSetHashBase64Url: requiredString(record, "epochSetHashBase64Url", what),
    wordlist: {
      id: requiredString(wordlist, "id", what),
      wordsCount: requiredNumber(wordlist, "wordsCount", what),
    },
    kdf: parseKdfParams(record, what),
    aead: parseBackupAead(record, what),
    ciphertextBase64Url: requiredString(record, "ciphertextBase64Url", what),
  };
}

function parseBootstrapSummary(raw: string): FscpBootstrapPlaintextSummary {
  const what = "bootstrap backup summary";
  const record = parseJsonRecord(raw, what);
  const epochs = requiredArray(record, "keyEpochs", what).map((entry) => {
    if (typeof entry !== "object" || entry === null || Array.isArray(entry)) {
      throw new FscpFacadeError("FSCP facade returned a non-object key epoch", null);
    }
    const epoch = entry as Record<string, unknown>;
    return {
      keyEpochId: requiredString(epoch, "keyEpochId", what),
      status: requiredString(epoch, "status", what) as FscpKeyEpochStatus,
      epochAccountIdentityPublicKeyBase64Url: requiredString(
        epoch,
        "epochAccountIdentityPublicKeyBase64Url",
        what,
      ),
      conversationKeyBackupCount: requiredNumber(epoch, "conversationKeyBackupCount", what),
    };
  });
  return { primaryKeyEpochId: requiredString(record, "primaryKeyEpochId", what), keyEpochs: epochs };
}

function parseUnpinnedDm(raw: string): FscpUnpinnedDm {
  const record = parseJsonRecord(raw, "unpinned DM");
  const plaintextRaw = requiredString(record, "plaintextJson", "unpinned DM");
  const envelopeRaw = requiredString(record, "envelopeJson", "unpinned DM");
  const envelope = parseJsonRecord(envelopeRaw, "DM envelope");
  return {
    plaintext: parsePlaintext(plaintextRaw),
    envelope: {
      version: requiredNumber(envelope, "version", "DM envelope"),
      messageUuid: requiredString(envelope, "messageUuid", "DM envelope"),
      conversationUuid: requiredString(envelope, "conversationUuid", "DM envelope"),
      keyEpochId: requiredString(envelope, "keyEpochId", "DM envelope"),
      senderUserUuid: requiredString(envelope, "senderUserUuid", "DM envelope"),
      senderDeviceUuid: requiredString(envelope, "senderDeviceUuid", "DM envelope"),
      messageKeyId: requiredString(envelope, "messageKeyId", "DM envelope"),
      createdAt: requiredString(envelope, "createdAt", "DM envelope"),
      ciphertextBase64Url: requiredString(envelope, "ciphertextBase64Url", "DM envelope"),
      aead: parseBackupAead(envelope, "DM envelope"),
      recipients: requiredArray(envelope, "recipients", "DM envelope"),
      ...(typeof envelope.senderSigningPublicKeyBase64Url === "string"
        ? { senderSigningPublicKeyBase64Url: envelope.senderSigningPublicKeyBase64Url }
        : {}),
      ...(typeof envelope.frankTagBase64Url === "string"
        ? { frankTagBase64Url: envelope.frankTagBase64Url }
        : {}),
      ...(typeof envelope.senderSignatureBase64Url === "string"
        ? { senderSignatureBase64Url: envelope.senderSignatureBase64Url }
        : {}),
    },
  };
}

function parseGroupOpened(raw: string): FscpGroupOpenedMessage {
  const what = "group message";
  const record = parseJsonRecord(raw, what);
  const plaintext = record.plaintext;
  if (typeof plaintext !== "object" || plaintext === null) {
    throw new FscpFacadeError(`FSCP facade returned ${what} without plaintext`, null);
  }
  return {
    plaintext: parsePlaintextValue(plaintext),
    conversationUuid: requiredString(record, "conversationUuid", what),
    messageUuid: requiredString(record, "messageUuid", what),
    senderUserUuid: requiredString(record, "senderUserUuid", what),
    createdAt: requiredString(record, "createdAt", what),
  };
}

function parseOrganizerOpened(raw: string): FscpOrganizerOpenedState {
  const what = "organizer state";
  const record = parseJsonRecord(raw, what);
  const state = parseOrganizerState(requiredRecord(record, "state", what));
  return {
    state,
    revision: requiredNumber(record, "revision", what),
    updatedAt: requiredString(record, "updatedAt", what),
  };
}

/** Shape check of the normalized v1 organizer state the kernel seals and returns. */
function parseOrganizerState(state: Record<string, unknown>): FscpOrganizerState {
  const what = "organizer state";
  if (
    typeof state.type !== "string" ||
    typeof state.version !== "number" ||
    typeof state.clientUpdatedAt !== "string" ||
    !Array.isArray(state.entities)
  ) {
    throw new FscpFacadeError(`FSCP facade returned an unexpected ${what}`, null);
  }
  for (const key of [
    "archivedByPeer",
    "mutedByPeer",
    "archivedByConversation",
    "mutedByConversation",
  ]) {
    requiredRecord(state, key, what);
  }
  return state as unknown as FscpOrganizerState;
}

/** The seven operation names of the seam, in the Rust table order. */
const FSCP_TRANSPORT_OPS: readonly FscpTransportOp[] = Object.freeze([
  "getE2eState",
  "getKeyBackup",
  "putKeyBackup",
  "putMyE2ePublicKey",
  "tryGetUserE2ePublicKey",
  "checkEpoch",
  "postEpochs",
]);

const FSCP_BOOTSTRAP_STATUSES: readonly FscpBootstrapStatusName[] = Object.freeze([
  "ready",
  "not_initialized",
  "needs_restore",
  "wrong_password",
  "backup_not_found",
  "key_mismatch",
  "orphan_local_profile",
  "registration_pending",
  "transient_error",
]);

const FSCP_TRANSPORT_FAILURE_CLASSES: readonly FscpTransportFailureClassName[] = Object.freeze([
  "transient",
  "wrong_password",
  "not_found",
  "permanent",
]);

const FSCP_PENDING_OPERATIONS: readonly FscpPendingOperationName[] = Object.freeze([
  "publish",
  "sync_device_uuid",
]);

const FSCP_BACKUP_SKIP_REASONS: readonly FscpBackupSkipReasonName[] = Object.freeze([
  "not_ready",
  "locked_or_frozen",
  "unchanged",
  "no_password",
  "conflict",
  "upload_error",
  "not_authenticated",
  "pubkey_mismatch",
  "self_check_failed",
  "malformed",
  "kdf_failed",
  "transient_error",
]);

/** Narrow one frozen vocabulary member, or fail the call. */
function oneOf<T extends string>(
  value: unknown,
  allowed: readonly T[],
  key: string,
  what: string,
): T {
  if (typeof value === "string" && (allowed as readonly string[]).includes(value)) {
    return value as T;
  }
  throw new FscpFacadeError(`FSCP facade returned ${what} with an unexpected ${key}`, null);
}

/** Narrow an optional frozen vocabulary member; an absent key stays absent. */
function optionalOneOf<T extends string>(
  value: unknown,
  allowed: readonly T[],
  key: string,
  what: string,
): T | undefined {
  return value === undefined ? undefined : oneOf(value, allowed, key, what);
}

/** Parse the request envelope Rust hands the host callback. */
function parseTransportRequest(raw: string): FscpTransportRequest {
  const what = "transport request";
  const record = parseJsonRecord(raw, what);
  const op = oneOf(record.op, FSCP_TRANSPORT_OPS, "op", what);
  switch (op) {
    case "tryGetUserE2ePublicKey":
      return { op, ownerUserUuid: requiredString(record, "ownerUserUuid", what) };
    case "putMyE2ePublicKey":
    case "putKeyBackup":
    case "checkEpoch":
    case "postEpochs":
      if (!("payload" in record)) {
        throw new FscpFacadeError(`FSCP facade sent a ${what} without payload`, null);
      }
      return { op, payload: record.payload };
    case "getE2eState":
    case "getKeyBackup":
      return { op };
  }
}

type FscpTransportFailure = Extract<FscpTransportResponse, { ok: false }>;

/** One host-classified transport failure, or null when it is outside the frozen vocabulary. */
function parseTransportFailure(error: unknown): FscpTransportFailure | null {
  if (error === "network" || error === "deadline" || error === "protocol") {
    return { ok: false, error };
  }
  if (typeof error === "object" && error !== null && !Array.isArray(error)) {
    const status = (error as { status?: unknown }).status;
    if (typeof status === "number" && Number.isInteger(status) && status >= 0 && status <= 65_535) {
      return { ok: false, error: { status } };
    }
  }
  return null;
}

/**
 * Check an answer before it reaches Rust: the facade rejects anything outside the frozen envelope
 * with `transportResponseInvalid`, and an unclassified handler result must not be reported as a
 * network failure it never observed.
 */
function normalizeTransportResponse(response: unknown): FscpTransportResponse {
  if (typeof response !== "object" || response === null) {
    return { ok: false, error: "protocol" };
  }
  const candidate = response as { ok?: unknown; body?: unknown; error?: unknown };
  if (candidate.ok === true) {
    return { ok: true, body: candidate.body ?? null };
  }
  if (candidate.ok !== false) {
    return { ok: false, error: "protocol" };
  }
  return parseTransportFailure(candidate.error) ?? { ok: false, error: "protocol" };
}

/**
 * Install the host transport bridge both facades share.
 *
 * Rust calls the installed callback with the frozen request envelope; the bridge parses it into a
 * typed request, hands that to `handler`, and answers Rust with the frozen response envelope. An
 * unreadable request and an unclassified handler exception both answer `protocol`, so neither is
 * ever retried as a network failure.
 */
export function installFscpTransport(glue: FscpWasmGlue, handler: FscpTransportHandler): void {
  const bridge = async (requestJson: string): Promise<string> => {
    let request: FscpTransportRequest;
    try {
      request = parseTransportRequest(requestJson);
    } catch {
      // The request is built by Rust, so an unreadable one is an artifact mismatch.
      return JSON.stringify({ ok: false, error: "protocol" });
    }
    let response: unknown;
    try {
      response = await handler(request);
    } catch {
      // A host that cannot classify its own failure is not retried.
      return JSON.stringify({ ok: false, error: "protocol" });
    }
    return JSON.stringify(normalizeTransportResponse(response));
  };
  glue.fscp_transport_set(bridge);
}

function parseBootstrapProjection(raw: string): FscpBootstrapProjection {
  return parseBootstrapProjectionRecord(parseJsonRecord(raw, "bootstrap projection"));
}

function parseBootstrapProjectionRecord(
  record: Record<string, unknown>,
): FscpBootstrapProjection {
  const what = "bootstrap projection";
  const hasLocalMaterial = record.hasLocalMaterial;
  if (typeof hasLocalMaterial !== "boolean") {
    throw new FscpFacadeError(`FSCP facade returned ${what} without hasLocalMaterial`, null);
  }
  const projection: {
    -readonly [K in keyof FscpBootstrapProjection]: FscpBootstrapProjection[K];
  } = {
    status: oneOf(record.status, FSCP_BOOTSTRAP_STATUSES, "status", what),
    hasLocalMaterial,
  };
  const reason = optionalOneOf(record.reason, FSCP_PENDING_OPERATIONS, "reason", what);
  if (reason !== undefined) projection.reason = reason;
  const failureClass = optionalOneOf(
    record.failureClass,
    FSCP_TRANSPORT_FAILURE_CLASSES,
    "failureClass",
    what,
  );
  if (failureClass !== undefined) projection.failureClass = failureClass;
  if ("deviceKeyId" in record) {
    const deviceKeyId = record.deviceKeyId;
    if (deviceKeyId !== null && typeof deviceKeyId !== "string") {
      throw new FscpFacadeError(`FSCP facade returned ${what} with an unexpected deviceKeyId`, null);
    }
    projection.deviceKeyId = deviceKeyId;
  }
  if ("keyEpochId" in record) {
    projection.keyEpochId = requiredString(record, "keyEpochId", what);
  }
  if ("agreementPublicKeyBase64Url" in record) {
    projection.agreementPublicKeyBase64Url = requiredString(
      record,
      "agreementPublicKeyBase64Url",
      what,
    );
  }
  if ("signingPublicKeyBase64Url" in record) {
    projection.signingPublicKeyBase64Url = requiredString(
      record,
      "signingPublicKeyBase64Url",
      what,
    );
  }
  if ("backupRevision" in record) {
    projection.backupRevision = requiredNumber(record, "backupRevision", what);
  }
  if ("read" in record) {
    const read = requiredRecord(record, "read", what);
    if (typeof read.e2eState !== "boolean" || typeof read.backup !== "boolean") {
      throw new FscpFacadeError(`FSCP facade returned ${what} with an unexpected read`, null);
    }
    projection.read = { e2eState: read.e2eState, backup: read.backup };
  }
  return projection;
}

function parseSyncOnLoginResult(raw: string): FscpSyncOnLoginResult {
  const what = "login sync result";
  const record = parseJsonRecord(raw, what);
  const backupUploaded = record.backupUploaded;
  if (typeof backupUploaded !== "boolean") {
    throw new FscpFacadeError(`FSCP facade returned ${what} without backupUploaded`, null);
  }
  const result: {
    -readonly [K in keyof FscpSyncOnLoginResult]: FscpSyncOnLoginResult[K];
  } = {
    bootstrap: parseBootstrapProjectionRecord(requiredRecord(record, "bootstrap", what)),
    backupUploaded,
  };
  const skipReason = optionalOneOf(record.skipReason, FSCP_BACKUP_SKIP_REASONS, "skipReason", what);
  if (skipReason !== undefined) result.skipReason = skipReason;
  return result;
}

function parseEnsureKeyBackupResult(raw: string): FscpEnsureKeyBackupResult {
  const what = "key backup result";
  const record = parseJsonRecord(raw, what);
  const uploaded = record.uploaded;
  if (typeof uploaded !== "boolean") {
    throw new FscpFacadeError(`FSCP facade returned ${what} without uploaded`, null);
  }
  const result: {
    -readonly [K in keyof FscpEnsureKeyBackupResult]: FscpEnsureKeyBackupResult[K];
  } = { uploaded };
  const skipReason = optionalOneOf(record.skipReason, FSCP_BACKUP_SKIP_REASONS, "skipReason", what);
  if (skipReason !== undefined) result.skipReason = skipReason;
  return result;
}

function parseEpochCheckResponse(raw: string): FscpEpochCheckResponse {
  const what = "epoch check answer";
  const record = parseJsonRecord(raw, what);
  if (record.ok === true) {
    const body = record.body;
    if (typeof body !== "object" || body === null || Array.isArray(body)) {
      throw new FscpFacadeError(`FSCP facade returned an unexpected ${what}`, null);
    }
    return { ok: true, body };
  }
  if (record.ok === false) {
    const failure = parseTransportFailure(record.error);
    if (failure !== null) return failure;
  }
  throw new FscpFacadeError(`FSCP facade returned an unexpected ${what}`, null);
}

/** Frozen missing-field names of an `unverifiable` franking verdict. */
const FRANKING_REVIEW_MISSING_FIELDS: readonly FrankingReviewerMissingField[] = Object.freeze([
  "frankingKeyBase64Url",
  "frankTagBase64Url",
  "serverFrankReceipt",
]);

function parseFrankingReviewResult(raw: string): FrankingReviewerResult {
  const what = "franking review result";
  const record = parseJsonRecord(raw, what);
  const blocks = record.blocks;
  if (blocks !== null && !Array.isArray(blocks)) {
    throw new FscpFacadeError(`FSCP facade returned ${what} without blocks`, null);
  }
  if (blocks !== null) {
    if (blocks.length > FRANKING_REVIEW_MAX_BLOCKS) {
      throw new FscpFacadeError(`FSCP facade returned ${what} with too many blocks`, null);
    }
    if (
      blocks.some(
        (block) =>
          typeof block !== "object" ||
          block === null ||
          Array.isArray(block) ||
          typeof (block as { kind?: unknown }).kind !== "string",
      )
    ) {
      throw new FscpFacadeError(`FSCP facade returned ${what} with a malformed block`, null);
    }
  }
  return {
    // Block shapes are the FSCP plaintext model owned by the protocol, not by this wrapper.
    blocks: blocks === null ? null : (blocks as readonly FrankingReviewedBlock[]),
    verified: parseFrankingReviewVerdict(requiredRecord(record, "verified", what)),
  };
}

function parseFrankingReviewVerdict(
  verdict: Record<string, unknown>,
): FrankingReviewerVerdict {
  if (verdict.ok === true) return { ok: true };
  if (verdict.ok !== false) {
    throw new FscpFacadeError("FSCP facade returned an unexpected franking verdict", null);
  }
  if (verdict.reason === "commit-mismatch" || verdict.reason === "receipt-signature-invalid") {
    return { ok: false, reason: verdict.reason };
  }
  if (verdict.reason === "unverifiable") {
    const rawMissing = requiredArray(verdict, "missing", "franking verdict");
    if (rawMissing.length > FRANKING_REVIEW_MISSING_FIELDS.length) {
      throw new FscpFacadeError(
        "FSCP facade returned too many franking missing fields",
        null,
      );
    }
    const missing = rawMissing.map((field) => {
      if (
        typeof field === "string" &&
        (FRANKING_REVIEW_MISSING_FIELDS as readonly string[]).includes(field)
      ) {
        return field as FrankingReviewerMissingField;
      }
      throw new FscpFacadeError(
        "FSCP facade returned an unexpected franking missing field",
        null,
      );
    });
    if (new Set(missing).size !== missing.length) {
      throw new FscpFacadeError(
        "FSCP facade returned duplicate franking missing fields",
        null,
      );
    }
    return { ok: false, reason: "unverifiable", missing };
  }
  throw new FscpFacadeError("FSCP facade returned an unexpected franking reason", null);
}

/** Runtime check that the loaded module is the `fscp` wasm-bindgen profile. */
function assertFscpWasmGlue(module: unknown): FscpWasmGlue {
  if (typeof module !== "object" || module === null) {
    throw new FscpFacadeError(
      "flora-client-web: the artifact is not a wasm-bindgen module",
      null,
    );
  }
  const candidate = module as Record<string, unknown>;
  const shape =
    typeof candidate.default === "function" &&
    typeof candidate.fscp_abi_version === "function" &&
    typeof candidate.fscp_import_session_state === "function" &&
    typeof candidate.fscp_open_dm_envelope === "function" &&
    typeof candidate.fscp_safety_number === "function" &&
    typeof candidate.fscp_replay_gate_new === "function" &&
    typeof candidate.fscp_profile_load === "function" &&
    typeof candidate.fscp_profile_persist === "function" &&
    typeof candidate.fscp_profile_clear === "function" &&
    typeof candidate.fscp_profile_clear_all === "function" &&
    typeof candidate.fscp_create_key_backup === "function" &&
    typeof candidate.fscp_restore_key_backup === "function" &&
    typeof candidate.fscp_bootstrap_key_backup_plaintext === "function" &&
    typeof candidate.fscp_create_recovery_backup === "function" &&
    typeof candidate.fscp_restore_recovery_backup === "function" &&
    typeof candidate.fscp_recovery_phrase_generate === "function" &&
    typeof candidate.fscp_recovery_phrase_normalize === "function" &&
    typeof candidate.fscp_recovery_phrase_validate === "function" &&
    typeof candidate.fscp_build_dm_envelope === "function" &&
    typeof candidate.fscp_open_dm_envelope_unpinned === "function" &&
    typeof candidate.fscp_build_group_envelope === "function" &&
    typeof candidate.fscp_open_group_envelope === "function" &&
    typeof candidate.fscp_is_group_wire === "function" &&
    typeof candidate.fscp_build_organizer_envelope === "function" &&
    typeof candidate.fscp_open_organizer_envelope === "function" &&
    typeof candidate.fscp_is_organizer_wire === "function" &&
    typeof candidate.fscp_plaintext_preview === "function" &&
    typeof candidate.fscp_dm_conversation_uuid === "function" &&
    typeof candidate.fscp_is_dm_wire === "function" &&
    typeof candidate.fscp_transport_set === "function" &&
    typeof candidate.fscp_resolve_material === "function" &&
    typeof candidate.fscp_sync_on_login === "function" &&
    typeof candidate.fscp_ensure_key_backup === "function" &&
    typeof candidate.fscp_check_epoch === "function" &&
    typeof candidate.fscp_review_franking_disclosure === "function" &&
    typeof candidate.FscpSessionState === "function" &&
    typeof candidate.FscpReplayGate === "function";
  if (!shape) {
    throw new FscpFacadeError(
      "flora-client-web: the artifact at the configured path is not the FSCP profile",
      null,
    );
  }
  if (
    typeof candidate.fscp_safety_number_v2 !== "function" ||
    typeof candidate.fscp_v2_store_clear !== "function"
  ) {
    throw new FscpFacadeError(
      "flora-client-web: the FSCP artifact was built without the `fcs2` feature; " +
        "rebuild it with `--features fscp,fcs2`",
      null,
    );
  }
  return module as FscpWasmGlue;
}
