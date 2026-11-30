/**
 * Wasm-backed FSCP facade, ABI v2: read/decrypt, send, sealed persistence, the FCS-2 replay gate
 * and the FCS-2 safety number.
 *
 * `@flora/client-core/fscp` re-exported the TypeScript SoT and the browser artifact exposed no FSCP
 * export (`documents/plan/p6_3a_inventory.md` §4). This module is the thin typed wrapper over the
 * `flora-client-web` `fscp` profile: it loads the wasm module and forwards calls. Wire assembly,
 * decryption, signature verification, RKE unwrap, the safety-number hash and the at-rest sealing all
 * live in Rust; there is no TypeScript crypto and no TypeScript fallback in this path.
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
 * artifact only with `fcs2`. A web device publishes `previewKey: null` and has no preview surface
 * here (D28/D39).
 */

/** ABI version the wrappers understand (`fscp_abi_version` in the Rust facade). */
export const FSCP_FACADE_ABI_VERSION = 2;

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
} as const);

/** Union of the known stable codes; a newer wasm build may report a number outside it. */
export type FscpFacadeErrorCode =
  (typeof FSCP_FACADE_ERROR_CODES)[keyof typeof FSCP_FACADE_ERROR_CODES];

/**
 * Exact user-facing text of every decrypt-class failure (`fscp_v2.md` §16).
 *
 * This constant is the single canonical copy on the client: the Rust facade throws a numeric code
 * and never a localised string. Call {@link fscpDecryptErrorText} instead of comparing against this
 * string, so a non-decrypt code is never shown as a decrypt failure.
 */
export const FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать";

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
  /** Fresh replay/freshness store for the gated read. */
  fscp_replay_gate_new(): FscpWasmReplayGate;
  FscpSessionState: unknown;
  FscpReplayGate: unknown;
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
  const abi = glue.fscp_abi_version();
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
    version: () => raw.version(),
    free: () => raw.free(),
  };
}

function createFacade(glue: FscpWasmGlue): FscpFacade {
  return {
    fscpAbiVersion: () => glue.fscp_abi_version(),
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
  };
}

/** Normalize anything the wasm boundary throws into {@link FscpFacadeError}. */
function toFacadeError(error: unknown): FscpFacadeError {
  if (error instanceof FscpFacadeError) return error;
  if (typeof error === "number" && Number.isInteger(error) && error > 0) {
    return new FscpFacadeError(`FSCP facade failed (code ${error})`, error);
  }
  const message = error instanceof Error ? error.message : "FSCP facade call failed";
  return new FscpFacadeError(message, null);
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
    typeof candidate.FscpSessionState === "function" &&
    typeof candidate.FscpReplayGate === "function";
  if (!shape) {
    throw new FscpFacadeError(
      "flora-client-web: the artifact at the configured path is not the FSCP profile",
      null,
    );
  }
  if (typeof candidate.fscp_safety_number_v2 !== "function") {
    throw new FscpFacadeError(
      "flora-client-web: the FSCP artifact was built without the `fcs2` feature; " +
        "rebuild it with `--features fscp,fcs2`",
      null,
    );
  }
  return module as FscpWasmGlue;
}
