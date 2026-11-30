/**
 * Wasm-backed FSCP facade, read/decrypt slice (ABI v1).
 *
 * `@flora/client-core/fscp` re-exported the TypeScript SoT and the browser artifact exposed no FSCP
 * export (`documents/plan/p6_3a_inventory.md` §4). This module is the thin typed wrapper over the
 * `flora-client-web` `fscp` profile: it loads the wasm module and forwards calls. Decryption,
 * signature verification, RKE unwrap and the safety-number hash live in Rust; there is no
 * TypeScript crypto and no TypeScript fallback in this path.
 *
 * # Artifact
 *
 * The module is served from `apps/web/public/flora-client/` (hyphen), so the default URL is
 * `/flora-client/flora_client_web.js`. The artifact must be built with the `fscp` profile:
 * `tsx ./scripts/build_flora_client_wasm.ts fscp`. A `core`-profile artifact has no FSCP exports
 * and `initFscpFacade` rejects it.
 *
 * # Errors
 *
 * Every fallible wasm entry throws a stable numeric code; the wrapper converts it to
 * [`FscpFacadeError`] with `code` set. The numbers are frozen and mirrored by
 * [`FSCP_FACADE_ERROR_CODES`] (source of truth: `FscpFacadeErrorCode` in
 * `flora_client_web/src/web/fscp_facade.rs`). Loading/ABI failures carry `code: null`.
 *
 * # Persistence is not ABI v1
 *
 * The facade only reads: [`FscpSessionState`] takes the serialized profile in and never serializes
 * it back, so key material travels JS→wasm only and no call returns a state blob. Slice 2 adds a
 * sealed `persistSessionState` writer: serialization happens inside Rust, the sealed writer produces
 * ciphertext, and the JS callback receives only ciphertext.
 */

/** ABI version the wrappers understand (`fscp_abi_version` in the Rust facade). */
export const FSCP_FACADE_ABI_VERSION = 1;

/** Stable numeric failure codes thrown by the Rust facade. */
export const FSCP_FACADE_ERROR_CODES = Object.freeze({
  /** The serialized session state is not a decodable profile record. */
  invalidSessionState: 1,
  /** Reserved for the slice 2 sealed persistence writer: the state could not be serialized. */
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
} as const);

/** Union of the known stable codes; a newer wasm build may report a number outside it. */
export type FscpFacadeErrorCode =
  (typeof FSCP_FACADE_ERROR_CODES)[keyof typeof FSCP_FACADE_ERROR_CODES];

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
 * Plaintext root shape returned by `openDmEnvelope` (`FscpMessagePlaintext`, camelCase).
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
 * Opaque in-memory session state.
 *
 * The value is the wasm-bindgen handle: key material lives in Rust, JavaScript sees one method and
 * no fields. The input blob is the `FscpProfileRecord` JSON the host holds for the read path; ABI v1
 * has no way to serialize it back.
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
  /** Release the wasm-side handle (wasm-bindgen `free`). */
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

/** Parameters of {@link FscpFacade.safetyNumber}. */
export type SafetyNumberParams = {
  keyEpochId: string;
  conversationUuid: string;
  /** Ed25519 epoch account identity public key of participant A, unpadded base64url. */
  identityPublicKeyA: string;
  /** Ed25519 epoch account identity public key of participant B, unpadded base64url. */
  identityPublicKeyB: string;
};

/** Typed FSCP facade over one instantiated wasm module (read/decrypt path only). */
export type FscpFacade = {
  /** ABI version reported by the module (already checked against {@link FSCP_FACADE_ABI_VERSION}). */
  fscpAbiVersion(): number;
  /** Parse the serialized state into an opaque handle. */
  importSessionState(serialized: string): FscpSessionState;
  /** Open one DM envelope; returns the plaintext. */
  openDmEnvelope(params: OpenDmEnvelopeParams): FscpOpenedPlaintext;
  /** Safety number v1: lowercase hex SHA-256, participant order independent. */
  safetyNumber(params: SafetyNumberParams): string;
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
  FscpSessionState: unknown;
};

/** Static artifact path: `apps/web/public/flora-client/flora_client_web.js`. */
export const FSCP_WASM_MODULE_PATH = "/flora-client/flora_client_web.js";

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

function createFacade(glue: FscpWasmGlue): FscpFacade {
  const guarded = <T>(call: () => T): T => {
    try {
      return call();
    } catch (error) {
      throw toFacadeError(error);
    }
  };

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
    safetyNumber: (params) =>
      guarded(() =>
        glue.fscp_safety_number(
          params.keyEpochId,
          params.conversationUuid,
          params.identityPublicKeyA,
          params.identityPublicKeyB,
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
    typeof candidate.FscpSessionState === "function";
  if (!shape) {
    throw new FscpFacadeError(
      "flora-client-web: the artifact at the configured path is not the FSCP profile",
      null,
    );
  }
  return module as FscpWasmGlue;
}
