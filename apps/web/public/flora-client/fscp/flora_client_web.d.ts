/* tslint:disable */
/* eslint-disable */

/**
 * In-memory replay/freshness store of the FCS-2 inbound gate.
 *
 * The store keeps the two §5.3/§6.5 duplicate keys and the result of the first accepted message.
 * Classification mirrors `fscp_client::v2::replay::classify_inbound_replay_v2` — a stored
 * `messageUuid` wins over a consumed position, a stored result with different coordinates is a
 * conflict, and a consumed position without a stored result is a silent drop (D37). The kernel
 * owner of that rule is the replay module above; `FCS2-5a` replaces this facade-local bookkeeping
 * with `FscpV2ReplayStore` + `gate_inbound_dm_v2` when the `fcs2` feature reaches this crate.
 *
 * The store is in memory and process-local: a caller that needs durability persists the verdicts
 * itself (the kernel's port contract), which is part of the same `FCS2-5a` wiring.
 */
export class FscpReplayGate {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Classify one identity: `0` fresh, `1` exact stored replay, `2` position-only duplicate.
     *
     * A pure read: the store is not mutated, so a caller can ask before deciding to decrypt.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed object and
     * [`FscpFacadeErrorCode::ReplayIdentityConflict`] when the `messageUuid` is stored with other
     * ratchet coordinates.
     */
    checkReplay(replay_identity_json: string): number;
    /**
     * Mark `(sessionId, dhPublic, n)` consumed without storing a plaintext.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed object.
     */
    recordRatchetPosition(replay_identity_json: string): void;
    /**
     * Stored plaintext JSON of an exact replay, or `null` when nothing is stored.
     *
     * # Errors
     *
     * Throws the same codes as [`Self::check_replay`]; a stored `messageUuid` with different
     * coordinates is a conflict, never an empty result.
     */
    storedPlaintext(replay_identity_json: string): string | undefined;
    /**
     * Mutation counter: bumped by every recorded verdict and never by a duplicate read.
     */
    version(): number;
}

/**
 * In-memory FSCP session state imported from its opaque serialized form.
 *
 * The handle holds zeroizing key material and the profile record inside Rust; JavaScript receives a
 * wasm-bindgen pointer with methods and no fields. Key material travels only from the host into
 * wasm, and the only way state leaves this handle is the sealed envelope of
 * [`Self::persist_session_state`].
 */
export class FscpSessionState {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Build a signed v1 DM wire from this state, the two ids and the plaintext body.
     *
     * The receiver's agreement public key is an input: the caller reads the published
     * `UserE2ePublicKey` and passes it as unpadded base64url, so the facade never derives another
     * account's key. `message_uuid`, `message_key_id` and `created_at` are inputs as well — the
     * facade reads no ambient clock and generates no ids.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] for a malformed id, key or timestamp,
     * [`FscpFacadeErrorCode::SigningKeyUnavailable`] when the material has no signing seed, and
     * [`FscpFacadeErrorCode::EnvelopeBuildFailed`] when the kernel refuses the inputs.
     */
    buildDmEnvelope(sender_user_uuid: string, receiver_user_uuid: string, receiver_agreement_public_key_base64_url: string, body: string, message_uuid: string, message_key_id: string, created_at: string): string;
    /**
     * Open one DM envelope addressed to the viewer and check the expected sender.
     *
     * `expected_sender_user_uuid` is required: an empty or different value fails closed with
     * [`FscpFacadeErrorCode::SenderMismatch`]. `expected_sender_device_uuid` is optional and is
     * checked when present. The successful result is the plaintext JSON
     * (`FscpMessagePlaintext`, camelCase).
     *
     * # Errors
     *
     * Throws the [`FscpFacadeErrorCode`] of the failing step as a JS number.
     */
    openDmEnvelope(wire: string, viewer_user_uuid: string, expected_sender_user_uuid: string, expected_sender_device_uuid: string | null | undefined, allow_unsigned_legacy: boolean): string;
    /**
     * Gated read of one DM envelope: consult the replay store before any decrypt.
     *
     * The gate is mandatory: a call without it throws
     * [`FscpFacadeErrorCode::ReplayStoreRequired`] and never touches the wire. A fresh wire is
     * decrypted and its result recorded; an exact duplicate returns the stored plaintext without
     * decrypting and without mutating the gate; a position-only duplicate returns the duplicate
     * verdict with no plaintext. The result is the verdict JSON
     * (`{"verdict":"fresh"|"exact_stored_replay"|"duplicate_without_stored_result","plaintext":…}`).
     *
     * `replay_identity_json` is the caller's parse of the two §5.3/§6.5 duplicate keys
     * (`senderDeviceUuid`, `messageUuid`, `sessionId`, `dhPublicBase64Url`, `ratchetN`). Deriving
     * them from a v2 envelope needs the `fcs2` kernel and is `FCS2-5a` wiring; the entry itself is
     * the pure gate surface and is not on any production read path.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::ReplayStoreRequired`] without a store or identity,
     * [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed identity,
     * [`FscpFacadeErrorCode::ReplayIdentityConflict`] when the `messageUuid` is stored with other
     * coordinates, and the open codes of a fresh wire.
     */
    openDmEnvelopeGated(wire: string, viewer_user_uuid: string, expected_sender_user_uuid: string, expected_sender_device_uuid: string | null | undefined, allow_unsigned_legacy: boolean, replay_identity_json: string | null | undefined, gate: FscpReplayGate): string;
    /**
     * Seal the imported profile with the origin's profile DEK and hand the ciphertext to JS.
     *
     * `on_sealed(sealedEnvelopeJson)` receives the `ClientStateEnvelope` of the profile kind: the
     * header plus AES-256-GCM ciphertext, never the DEK, the record or any base64 key. The
     * revision is read from the stored envelope through [`WebFscpKeyStorage`], so a second call
     * re-seals at a higher revision, and a stored profile that does not authenticate for
     * `owner_user_uuid` is refused with [`FscpFacadeErrorCode::ForeignSealedState`] instead of
     * being overwritten. The promise resolves with the revision it wrote.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
     * [`FscpFacadeErrorCode::ForeignSealedState`] for a foreign or corrupt stored profile,
     * [`FscpFacadeErrorCode::SealedStateUnavailable`] when the sealed writer cannot run, and
     * [`FscpFacadeErrorCode::SessionStateSerialization`] when the envelope cannot be serialized.
     */
    persistSessionState(owner_user_uuid: string, profile_id: string, on_sealed: Function): Promise<number>;
}

/**
 * Browser-side entry to the transport core for the `core` profile.
 *
 * Built with the web adapters over `flora_client::SignalsStream`. `core` is token-free
 * (`next_architecture.md` §8.1): it neither acquires nor refreshes credentials. The shell passes
 * the `Authorization` header value it already holds through [`Self::set_authorization`], because
 * `/api/auth/signals/stream` terminates on `flora-api` behind `Extension<CurrentUser>`.
 *
 * Not the production entry: `entry_abi_version`/`start`/`hydrate`/`on_sw_message`/
 * `on_browser_event`, the `apps/<App>/wasm-entry` cdylib and the export allowlist are Stage 2B
 * (P4), and the domain exports stay feature-gated until then.
 */
export class SignalsCore {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Build the core with the web adapters.
     *
     * # Errors
     *
     * Throws when there is no browser `Window` (see [`CoreInitError`]).
     */
    constructor();
    /**
     * Run exactly one signals-stream attempt.
     *
     * `onEvent(eventName, dataJson)` is called for every SSE event of the attempt, in stream
     * order. The promise resolves with the driver's next step as JSON when the attempt ends (the
     * server closed the body or the read failed): see `super::outcome`. Scheduling the wait and
     * looping belong to the driver (`flora_client::SignalsStream::run_attempt` returns the delay
     * instead of sleeping), so a long-lived stream keeps this promise pending by design.
     */
    runAttempt(on_event: Function): Promise<string>;
    /**
     * Complete `Authorization` header value of the next attempt, or `undefined` to send none.
     *
     * The shell writes the scheme (`Bearer <token>`); this crate never interprets it.
     */
    setAuthorization(authorization?: string | null): void;
    /**
     * Base URL prepended to the contract path, or `undefined` for same-origin.
     *
     * Applies to the next attempt; the shell passes the value of
     * `resolveRealtimeStreamApiRoot()` here.
     */
    setBaseUrl(base_url?: string | null): void;
}

/**
 * Apply a shadow import from the driver's JSON and return what was written.
 *
 * Input is the driver payload accepted by `plan_from_json`; output is
 * `ShadowImportApplied::to_json()` (`{written, alreadyImported}`). One non-extractable DEK per
 * profile namespace, sealed with AES-256-GCM; nonces come from `crypto.getRandomValues`.
 *
 * # Errors
 *
 * Throws the error message (planner, store or AEAD) — never key material or plaintext.
 */
export function applyShadowImport(input_json: string): Promise<string>;

/**
 * Rehearse the production import from the driver's JSON and report what it would write.
 *
 * Input is the driver payload accepted by `planFromJson`/`applyShadowImport` with the production
 * `profileId`; output is `{accountId, profileId, wouldWrite, alreadyPresent}`. No envelope, no key
 * ring record and no legacy source is written.
 *
 * # Errors
 *
 * Throws a message when the input is not JSON, the planner rejects the account/owner, IndexedDB is
 * unavailable or a stored envelope has an unknown newer version — never key material or plaintext.
 */
export function dryRunProductionImport(input_json: string): Promise<string>;

/**
 * ABI version of the FSCP JS facade.
 */
export function fscp_abi_version(): number;

/**
 * Import the opaque serialized session state into an in-memory handle.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSessionState`] if the blob is not a decodable profile
 * record (bad JSON, non-canonical base64url, unexpected key length, partial device keys).
 */
export function fscp_import_session_state(serialized: string): FscpSessionState;

/**
 * Open one DM envelope from a serialized session state (one-shot variant of
 * [`FscpSessionState::open`]).
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSessionState`] for a bad state and the decryption/sender
 * code of the failing step, as a JS number.
 */
export function fscp_open_dm_envelope(wire: string, session_state: string, viewer_user_uuid: string, expected_sender_user_uuid: string, expected_sender_device_uuid: string | null | undefined, allow_unsigned_legacy: boolean): string;

/**
 * Fresh replay/freshness store for [`FscpSessionState::open_gated`].
 */
export function fscp_replay_gate_new(): FscpReplayGate;

/**
 * Safety number v1 (lowercase hex SHA-256) of two epoch identity public keys.
 *
 * Identity keys are unpadded base64url; participant order does not matter (the preimage sorts
 * them). The value is frozen by `documents/test-vectors/fingerprint-v1.json`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSafetyNumberInput`] when a key is not 32 bytes of
 * unpadded base64url.
 */
export function fscp_safety_number(key_epoch_id: string, conversation_uuid: string, identity_public_key_a: string, identity_public_key_b: string): string;

/**
 * Safety number v2 (lowercase hex SHA-512, 128 characters) of both identity/epoch pairs.
 *
 * Each participant contributes `(userUuid, keyEpochId, Ed25519 public key, ML-DSA-65 public key)`.
 * `keyEpochId` is the epoch identity used in this 1:1 session, so the two sides may differ and
 * still compute the same number; the participant order does not matter (the kernel orders the
 * identities by public key). Available only with the `fcs2` feature; the value is frozen by
 * `tools/fscp_harness/goldens/safety_number_v2.json`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSafetyNumberV2Input`] when an id is not a UUID, a key is
 * not unpadded base64url, an Ed25519 key is not 32 bytes, an ML-DSA-65 key is not 1952 bytes, or
 * both identities carry the same signing keys.
 */
export function fscp_safety_number_v2(conversation_uuid: string, user_uuid_a: string, key_epoch_id_a: string, ed25519_public_key_a: string, ml_dsa65_public_key_a: string, user_uuid_b: string, key_epoch_id_b: string, ed25519_public_key_b: string, ml_dsa65_public_key_b: string): string;

/**
 * Build the shadow import plan from the driver's JSON and return it as JSON.
 *
 * Input is the same payload `applyShadowImport` takes; output is the planner's
 * `{accountId, profileId, steps[]}` (`flora_client_fscp_state/src/import.rs`). The driver needs
 * the ordered steps — kind and `migration_id` — before the write, so the non-secret import marker
 * can record the primary id without inventing a second format. This export performs no I/O.
 *
 * # Errors
 *
 * Throws a message when the input is not JSON or the planner rejects the account/owner; never key
 * material or plaintext.
 */
export function planShadowImport(input_json: string): string;

/**
 * Browser self-check of the adapter: generate → seal → open → wrong-AAD rejection.
 *
 * Exported for the `fscp` profile so the cutover can be exercised without a Rust test runner
 * (WebCrypto needs a real browser). Returns a small JSON object; never returns key material.
 *
 * # Errors
 *
 * Throws a message when WebCrypto is unavailable or the round-trip fails.
 */
export function stateAeadSelfCheck(): Promise<string>;

/**
 * Browser self-check of the keyring: meta round-trip, MAC, wrap policy, tamper, rotation.
 *
 * Exported for the `fscp` profile so the keyring can be exercised without a Rust test runner
 * (IndexedDB and WebCrypto need a real browser). The probe runs in the shadow namespace under a
 * fixed non-account id, removes its own records and returns a small JSON object of booleans; it
 * never returns key material or plaintext.
 *
 * # Errors
 *
 * Throws a message when WebCrypto/IndexedDB is unavailable or a step fails.
 */
export function stateKeyringSelfCheck(): Promise<string>;

/**
 * Browser self-check of the store: seal → write → read → open → stale write → remove.
 *
 * Exported for the `fscp` profile so the IndexedDB path can be exercised without a Rust test
 * runner. Returns a small JSON object; never returns key material or plaintext.
 *
 * # Errors
 *
 * Throws a message when IndexedDB/WebCrypto is unavailable or a step fails.
 */
export function stateStoreSelfCheck(): Promise<string>;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_fscpreplaygate_free: (a: number, b: number) => void;
    readonly __wbg_fscpsessionstate_free: (a: number, b: number) => void;
    readonly __wbg_signalscore_free: (a: number, b: number) => void;
    readonly applyShadowImport: (a: number, b: number) => any;
    readonly dryRunProductionImport: (a: number, b: number) => any;
    readonly fscp_abi_version: () => number;
    readonly fscp_import_session_state: (a: number, b: number) => [number, number, number];
    readonly fscp_open_dm_envelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number, number, number];
    readonly fscp_replay_gate_new: () => number;
    readonly fscp_safety_number: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly fscp_safety_number_v2: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number, p: number, q: number, r: number) => [number, number, number, number];
    readonly fscpreplaygate_checkReplay: (a: number, b: number, c: number) => [number, number, number];
    readonly fscpreplaygate_recordRatchetPosition: (a: number, b: number, c: number) => [number, number];
    readonly fscpreplaygate_storedPlaintext: (a: number, b: number, c: number) => [number, number, number, number];
    readonly fscpreplaygate_version: (a: number) => number;
    readonly fscpsessionstate_buildDmEnvelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number) => [number, number, number, number];
    readonly fscpsessionstate_openDmEnvelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => [number, number, number, number];
    readonly fscpsessionstate_openDmEnvelopeGated: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number, number];
    readonly fscpsessionstate_persistSessionState: (a: number, b: number, c: number, d: number, e: number, f: any) => any;
    readonly planShadowImport: (a: number, b: number) => [number, number, number, number];
    readonly signalscore_new: () => [number, number, number];
    readonly signalscore_runAttempt: (a: number, b: any) => any;
    readonly signalscore_setAuthorization: (a: number, b: number, c: number) => void;
    readonly signalscore_setBaseUrl: (a: number, b: number, c: number) => void;
    readonly stateAeadSelfCheck: () => any;
    readonly stateKeyringSelfCheck: () => any;
    readonly stateStoreSelfCheck: () => any;
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_522d0c86e3e17450___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_522d0c86e3e17450___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke_______true_: (a: number, b: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
