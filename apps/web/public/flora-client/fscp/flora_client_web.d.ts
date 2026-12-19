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
 * One owner-bound FCS-2 session handle for the browser artifact.
 *
 * Input and output cross the boundary as JSON strings; errors are the numeric
 * [`super::WebFscpV2FacadeErrorCode`].
 */
export class FscpV2Handle {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Return the §3.2 active bundle with its full one-time pre-key pool as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     */
    active_device_bundle(): string;
    /**
     * Open and atomically apply one §10.4 D2D recovery envelope.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     */
    apply_d2d_envelope(request_json: string): string;
    /**
     * Build and sign one §3.4 device approve v2 record; returns its six-field JSON body.
     *
     * # Errors
     *
     * Throws the `Approve`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     */
    approve_device(request_json: string): string;
    /**
     * Drop a persisted bootstrap attempt without touching the local history.
     *
     * # Errors
     *
     * Throws the `Bootstrap` code when the kernel refuses the owner or the vault fails, and
     * the `Store` code when the durable write fails.
     */
    bootstrap_discard(): Promise<void>;
    /**
     * Create the first v2 primary epoch for this handle's owner.
     *
     * `request_json` is the closed camelCase bootstrap request; the result is the closed
     * outcome JSON (`{"status":"bootstrapped",...}` or `{"status":"rejected",...}`).
     * The host transport must be configured first; without the callback the call fails
     * closed with the `Bootstrap` code instead of reaching the store.
     *
     * # Errors
     *
     * Throws the `Malformed` code for a bad request and the `Bootstrap` code for a missing
     * transport, a kernel refusal or a transport failure.
     */
    bootstrap_epoch(request_json: string): Promise<string>;
    /**
     * Return the §3.3 envelope copy of the stored device's active bundle as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     */
    device_bundle(): string;
    /**
     * Generate (or return) the device material for `spec_json`.
     *
     * # Errors
     *
     * Throws the `Store`/`Material`/`Malformed` code.
     */
    ensure_material(spec_json: string): string;
    /**
     * Answer one handshake and return the stored `sessionId`.
     *
     * # Errors
     *
     * Throws the same codes as [`Self::establish_outbound`].
     */
    establish_inbound(request_json: string): Promise<string>;
    /**
     * Establish the initiator side and return `{ sessionId, handshake }`.
     *
     * # Errors
     *
     * Throws the `Store`/`Session`/`Bundle`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
     */
    establish_outbound(bundle_json: string, recipient_one_time_pre_key_id?: string | null): Promise<string>;
    /**
     * Whether this handle is durable ([`Self::open`]) rather than realm-local ([`Self::new`]).
     */
    is_durable(): boolean;
    /**
     * Open an empty handle for `ownerUserUuid`.
     *
     * # Errors
     *
     * Throws the `Store` code when the owner normalizes to an empty string.
     */
    constructor(owner_user_uuid: string);
    /**
     * Open the durable handle of `profileId`/`ownerUserUuid`.
     *
     * [`Self::new`] is realm-local (a reload starts empty); `open` restores the sealed
     * `fscp.v2` envelope of this origin namespace and pairs the handle with the platform
     * [`Self::persist`] writes through.
     *
     * # Errors
     *
     * Throws the `Store` code when the owner normalizes to an empty string or the stored
     * envelope cannot be read, authenticated or decoded.
     */
    static open(profile_id: string, owner_user_uuid: string): Promise<FscpV2Handle>;
    /**
     * The plaintext this handle sent as `messageUuid`, as the JSON record or `null`.
     *
     * `null` means "this device did not send it": the caller then opens the wire on the
     * receive path. The read never mutates the store.
     *
     * # Errors
     *
     * Throws the `Malformed` code for a non-UUID id.
     */
    own_plaintext(message_uuid: string): Promise<string | undefined>;
    /**
     * The plaintext this handle sent for `wire`, as the JSON record or `null`.
     *
     * The 96-character index prefix is computed here from the exact wire, so the host never
     * slices the wire itself.
     *
     * # Errors
     *
     * Throws the same `Malformed` code as [`Self::own_plaintext`].
     */
    own_plaintext_for_wire(wire: string): Promise<string | undefined>;
    /**
     * Return the §3.2 pending bundle with its full one-time pre-key pool as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     */
    pending_device_bundle(): string;
    /**
     * Seal the current state and write it at the next revision.
     *
     * # Errors
     *
     * Throws the `Store` code for a realm-local handle, a taken borrow, a state that cannot
     * be encoded, or a vault/DEK/AEAD failure.
     */
    persist(): Promise<void>;
    /**
     * Resolve and verify a §10.4 D2D target; returns `{ deviceUuid, deviceKeyId, fingerprintHex }`.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     */
    prepare_d2d_target(request_json: string): Promise<string>;
    /**
     * Gate, verify and decrypt one DM; returns `{ outcome, plaintextJson }`.
     *
     * # Errors
     *
     * Throws the `Store`/`Receive`/`Malformed`/`MissingDeviceMaterial` code.
     */
    receive_dm(request_json: string): Promise<string>;
    /**
     * Gate, verify, check the D54 sender identity and decrypt one DM.
     *
     * Returns the closed checked-outcome object
     * (`outcome`/`plaintextJson`/`identity`/`keyChangeWarning`/`resetVerifiedState`/
     * `resetSafetyNumber`). A rejected or rebinding sender bundle throws the
     * `SenderIdentityRebind` code (11).
     *
     * # Errors
     *
     * Throws the `Store`/`Receive`/`Malformed`/`MissingDeviceMaterial` code, and
     * `SenderIdentityRebind` for a rejected or rebinding sender bundle.
     */
    receive_dm_checked(request_json: string): Promise<string>;
    /**
     * Checked receive that persists nothing, for a chat-list preview.
     *
     * Returns the same closed checked-outcome object as [`Self::receive_dm_checked`] but runs
     * against a discarded store snapshot, so the base engine keeps its replay rows, sessions
     * and identity anchors. A later real receive of the same wire still reports `firstContact`.
     *
     * # Errors
     *
     * Throws the same codes as [`Self::receive_dm_checked`], including `SenderIdentityRebind`
     * (11) for a rejected or rebinding sender bundle.
     */
    receive_dm_preview(request_json: string): Promise<string>;
    /**
     * Restore the account key backup with the account password and apply
     * every recovered epoch/session to the sealed store.
     *
     * `request_json` is `{ password, primaryKeyEpochId }`; the result is
     * `{ primaryKeyEpochId, epochsApplied }`. The host transport must be
     * configured first; the caller persists the store afterwards.
     *
     * # Errors
     *
     * Throws `Malformed` for a bad request, `Backup` for a missing,
     * unreadable or mismatched backup, `MissingDeviceMaterial` when the
     * store has no material for the primary epoch, and `Store` for a
     * store failure.
     */
    restore_key_backup(request_json: string): Promise<string>;
    /**
     * Decide the retry for a persisted send; returns the closed retry-action JSON.
     *
     * `outcome` is one of `acked|transportFailure|recipientsIncomplete|messageUuidConflict|
     * rejected`; `regeneratedMessageUuid` is the fresh id a rebuild would use. The stored
     * wire is returned only for `retryPersistedWire`.
     *
     * # Errors
     *
     * Throws the `Store` code when the outbox fails, and `Malformed` for a bad UUID, an
     * unknown outcome, a missing persisted record or a rebuild that reuses the stored id.
     */
    retry_pending_send(message_uuid: string, outcome: string, regenerated_message_uuid: string): Promise<string>;
    /**
     * Re-seal the server key backup under a new passphrase.
     *
     * `request_json` is `{ oldPassword, newPassword, updatedAt }`; the
     * result is `{ backupRevision: number | null }` (`null` when no backup
     * exists). Calls `/api/messaging/e2e/key-backup` through the installed
     * transport.
     *
     * # Errors
     *
     * Throws `Malformed` for a bad request, `Backup` for an unreadable
     * record/transport refusal and `Store` for a store failure.
     */
    rotate_key_backup_passphrase(request_json: string): Promise<string>;
    /**
     * Build and sign one §10.4 D2D recovery envelope; returns the public envelope object.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     */
    send_d2d_recovery(request_json: string): Promise<string>;
    /**
     * Build, sign and persist one DM; returns the exact `fscp2:` wire.
     *
     * # Errors
     *
     * Throws the `Store`/`Send`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
     */
    send_dm(request_json: string): Promise<string>;
    /**
     * Sign one canonical per-request device proof for the stored active device material.
     *
     * Returns `{ deviceUuid, timestampUnixSeconds, nonceBase64Url,
     * ed25519SignatureBase64Url, mlDsa65SignatureBase64Url }` as JSON.
     *
     * # Errors
     *
     * Throws the `MissingDeviceMaterial`/`Material`/`Malformed` code.
     */
    sign_device_proof(method: string, path_and_query: string): string;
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
 * Public projection of the bootstrap key-backup plaintext of the stored profile.
 *
 * The projection carries the epoch ids, the status, the epoch account identity public key and the
 * conversation-backup count. The two private halves of the plaintext stay in Rust: the sealed
 * backup entries build the plaintext themselves.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`]
 * and the storage codes of the sealed store.
 */
export function fscp_bootstrap_key_backup_plaintext(params_json: string): Promise<string>;

/**
 * Build a signed v1 DM wire from the stored profile of `ownerUserUuid`.
 *
 * Exactly one of `messageBody` (one text block) and `messagePayload` (a raw plaintext object:
 * blocks, reply, media) must be set. Material and the sender agreement key stay in Rust: the
 * caller passes ids only, and the receiver publishes the agreement public key it is addressed to.
 * `senderUserUuid` must be the stored owner: it is the id the envelope claims and signs, so the
 * facade refuses any other account with [`FscpFacadeErrorCode::InvalidBuildInput`] instead of
 * writing a self-signed inconsistency.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] for a malformed id, key or timestamp,
 * [`FscpFacadeErrorCode::InvalidBuildInput`] when the sender is not the stored owner, and for
 * a `messageBody`/`messagePayload` pair that is not exactly one of the two,
 * [`FscpFacadeErrorCode::ProfileNotStored`] when this namespace holds no profile,
 * [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode,
 * [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
 * [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
 */
export function fscp_build_dm_envelope(params_json: string): Promise<string>;

/**
 * Build one signed group wire from the stored profile of `ownerUserUuid`.
 *
 * The sender always receives a self-copy recipient row; the caller supplies the other members'
 * agreement public keys. Exactly one of `messageBody` and `messagePayload` must be set.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`],
 * [`FscpFacadeErrorCode::InvalidBuildInput`] when the roster exceeds the v1 limit,
 * [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
 * [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
 */
export function fscp_build_group_envelope(params_json: string): Promise<string>;

/**
 * Build one signed organizer wire from the stored profile of `ownerUserUuid`.
 *
 * `revision` is the caller's `current + 1`; `updatedAt` and `nowMs` are injected because the
 * facade reads no ambient clock.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidBuildInput`] for a revision below 1, a state over the v1
 * entity limit or a state that is not `chat-organizer` v1,
 * [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
 * [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
 */
export function fscp_build_organizer_envelope(params_json: string): Promise<string>;

/**
 * `POST` the FSCP epoch check and return the answer envelope.
 *
 * The only transport entry that needs no stored profile: `ownerUserUuid` and `profileId` are part
 * of the uniform params shape (and are validated as such), while the host owns the route, the
 * session and the CSRF token. The success answer is `{"ok": true, "body": <server body>}`; a
 * transport failure is reported with the same envelope the host uses, so the caller can skip the
 * check on an unknown answer.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::TransportNotConfigured`] when the host never configured the seam,
 * [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and
 * [`FscpFacadeErrorCode::TransportResponseInvalid`] when the host answered garbage.
 */
export function fscp_check_epoch(params_json: string): Promise<string>;

/**
 * Seal the stored profile into a password backup and return the payload JSON.
 *
 * Rust reads the material: the caller passes no key. The plaintext is the bootstrap key-backup
 * plaintext of that material, so a password backup always describes the profile that is on this
 * device, and the AAD user id is the normalised owner.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`] when this namespace holds no profile,
 * [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode,
 * [`FscpFacadeErrorCode::BackupBuildFailed`] when the kernel refuses the KDF parameters or the
 * AEAD, and the storage codes of the sealed store.
 */
export function fscp_create_key_backup(params_json: string): Promise<string>;

/**
 * Seal the stored profile into a recovery-phrase backup and return the payload JSON.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * [`FscpFacadeErrorCode::BackupBuildFailed`] and the storage codes of the sealed store.
 */
export function fscp_create_recovery_backup(params_json: string): Promise<string>;

/**
 * `conversationUuid` of the 1:1 conversation of two users, in either order.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] when an id is not a UUID.
 */
export function fscp_dm_conversation_uuid(owner_user_uuid: string, peer_user_uuid: string): string;

/**
 * Create or heal the server password backup from the material stored on this device.
 *
 * The entry reads the sealed profile, confirms the server-published agreement key is this
 * device's, and writes only when the password and the authority guards pass — the ordered checks
 * of `ensure_key_backup_on_server`. `authoritativeOverwrite` is `true` only where the password was
 * just proven current (`e2e_security.md` §570). The result is `{uploaded, skipReason?}`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::BackupBuildFailed`] for a local build refusal and
 * [`FscpFacadeErrorCode::OrchestrationFailed`] for a transport or server-key fault (the TS entry
 * rejects its promise at that point), plus [`FscpFacadeErrorCode::ProfileNotStored`] when the
 * namespace holds no profile and the seam / sealed-store codes described on
 * [`fscp_resolve_material`].
 */
export function fscp_ensure_key_backup(params_json: string): Promise<string>;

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
 * Whether the payload is a `fscp1:` DM wire.
 */
export function fscp_is_dm_wire(payload?: string | null): boolean;

/**
 * Whether the payload is a `fscpg1:` group wire.
 */
export function fscp_is_group_wire(payload?: string | null): boolean;

/**
 * Whether the payload is a `fscporg1:` organizer wire.
 */
export function fscp_is_organizer_wire(payload?: string | null): boolean;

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
 * Open one DM wire with the stored profile and no sender pin.
 *
 * This entry exists for the chat-list preview and the thread warm-up: both decrypt a wire that the
 * list endpoint already bound to a conversation, and neither renders a message. Thread rendering
 * keeps the pinned [`FscpSessionState::open`], which rejects a sender that differs from the
 * caller's expectation.
 *
 * The result is `{ "plaintextJson": …, "envelopeJson": … }`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * the storage codes of the sealed store and the decrypt categories of the wire.
 */
export function fscp_open_dm_envelope_unpinned(params_json: string): Promise<string>;

/**
 * Open one group wire addressed to `viewerUserUuid`.
 *
 * The result mirrors `FscpGroupDecryptedMessage`: `plaintext`, `conversationUuid`, `messageUuid`,
 * `senderUserUuid` and `createdAt`.
 *
 * v1 group wires authenticate the sender key embedded in the wire, not the account binding: the
 * caller must check `senderUserUuid` against the roster it trusts. The build side binds the sender
 * to the stored owner, so a profile cannot mint a wire attributed to another member.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * the storage codes of the sealed store and the decrypt categories of the wire.
 */
export function fscp_open_group_envelope(params_json: string): Promise<string>;

/**
 * Open one organizer wire owned by `ownerUserUuid`.
 *
 * `createdAtMs` and `clientUpdatedAt` are the deterministic defaults for a state that omits those
 * fields; the facade reads no ambient clock.
 *
 * The result is `{ "state": …, "revision": n, "updatedAt": … }`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * the storage codes of the sealed store and the decrypt categories of the wire.
 */
export function fscp_open_organizer_envelope(params_json: string): Promise<string>;

/**
 * Preview text of one message plaintext (`plaintextToPreview`).
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::MalformedPlaintext`] when the JSON is not a message plaintext.
 */
export function fscp_plaintext_preview(plaintext_json: string): string;

/**
 * Remove the stored profile of `ownerUserUuid`; an owner that is empty after normalisation is a
 * silent no-op, exactly like `clearFscpMaterialForUser`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and the storage
 * codes of the sealed store.
 */
export function fscp_profile_clear(params_json: string): Promise<void>;

/**
 * Remove every sealed profile of one origin namespace.
 *
 * The namespace is per origin (`client_state_envelope.md` §4), while a stored profile is AAD-bound
 * to its owner: after an account switch the new account cannot read the previous one's document.
 * The record is never exported back, so the client drops the document and migrates its own vault
 * record again. The previous account keeps its copy in the per-owner legacy vault.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and the sealed-store
 * codes when the document cannot be removed.
 */
export function fscp_profile_clear_all(params_json: string): Promise<void>;

/**
 * Public summary of the profile stored for `ownerUserUuid`, or `null`.
 *
 * The summary carries the ids and the public halves only: the profile record and every private
 * key stay inside the sealed store.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object,
 * [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
 * [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode, and the
 * storage codes of the sealed store.
 */
export function fscp_profile_load(params_json: string): Promise<string | undefined>;

/**
 * Validate one profile record and seal it into the store for `ownerUserUuid`.
 *
 * The write is all-or-nothing: the record is decoded and its material derived before anything is
 * sealed, the stored envelope is authenticated before the revision is bumped, and a foreign or
 * corrupt stored profile is refused instead of overwritten. The result is `{ "revision": n }`.
 *
 * The record carries no account id, so `ownerUserUuid` is the binding: the store seals the record
 * under that owner's AAD, and a read for another owner cannot authenticate.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSessionState`] when `recordJson` is not a decodable profile
 * record, [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
 * [`FscpFacadeErrorCode::ForeignSealedState`] when the stored profile belongs to another owner,
 * and [`FscpFacadeErrorCode::SealedStateUnavailable`] when the sealed writer cannot run.
 */
export function fscp_profile_persist(params_json: string): Promise<string>;

/**
 * Generate one 12-word recovery phrase from the platform entropy source.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::RandomUnavailable`] when the entropy source fails.
 */
export function fscp_recovery_phrase_generate(): string;

/**
 * Normalise a recovery phrase (lowercase, single spaces, trimmed).
 */
export function fscp_recovery_phrase_normalize(input: string): string;

/**
 * Validate a recovery phrase the way `validateRecoveryPhrase` does.
 *
 * The result is data, not an error: `null` means the phrase is well-formed, and a string is the
 * exact UI message of the kernel for the first problem (empty input, wrong word count, a word
 * outside the wordlist). The message is rendered by the caller, so it crosses the boundary as a
 * value and never as a thrown code.
 */
export function fscp_recovery_phrase_validate(input: string): string | undefined;

/**
 * Fresh replay/freshness store for [`FscpSessionState::open_gated`].
 */
export function fscp_replay_gate_new(): FscpReplayGate;

/**
 * Resolve what this device should do about the account's E2E keys, over the host transport.
 *
 * Runs the full `flora-client-fscp` resolve with the sealed store, the per-owner Web Lock, the
 * platform clock/RNG and the default retry budget. The material stays in Rust: the result is the
 * public projection (status, failure class, device/epoch ids, public halves, read flags); no key
 * bytes and no state blob cross the boundary.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::TransportNotConfigured`] when the host never configured the seam
 * (before the store is opened), [`FscpFacadeErrorCode::InvalidParams`] for a malformed params
 * object, [`FscpFacadeErrorCode::TransportResponseInvalid`] when the host answered garbage, and the
 * sealed-store / entropy codes of a local fault.
 */
export function fscp_resolve_material(params_json: string): Promise<string>;

/**
 * Decode and authenticate a password backup, then restore it into the sealed store.
 *
 * The backup payload is opened first and the store is written last, so a wrong password, a
 * tampered body or a plaintext that is not restorable material leaves the stored profile exactly
 * as it was. The key material never leaves Rust: the result is the same public summary
 * [`fscp_profile_load`] returns plus the revision the sealed store wrote.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidBackupPayload`] when `payloadJson` is not a key-backup
 * payload, [`FscpFacadeErrorCode::BackupAuthFailed`] for a wrong password or a tampered body,
 * [`FscpFacadeErrorCode::BackupKdfFailed`] when Argon2id cannot run here,
 * [`FscpFacadeErrorCode::BackupMalformed`] when the authenticated plaintext is not restorable,
 * [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner, and the sealed-store codes.
 */
export function fscp_restore_key_backup(params_json: string): Promise<string>;

/**
 * Decode and authenticate a recovery backup, then restore it into the sealed store.
 *
 * Same pipeline as [`fscp_restore_key_backup`] with the recovery phrase as the key material: the
 * payload is opened before the store is written, so a wrong phrase leaves the stored profile
 * untouched, and only the public summary plus the revision crosses back to JavaScript.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidBackupPayload`], [`FscpFacadeErrorCode::BackupAuthFailed`]
 * for a wrong phrase or a tampered body, [`FscpFacadeErrorCode::BackupKdfFailed`],
 * [`FscpFacadeErrorCode::BackupMalformed`] for a plaintext that is not restorable,
 * [`FscpFacadeErrorCode::InvalidOwner`] and the sealed-store codes.
 */
export function fscp_restore_recovery_backup(params_json: string): Promise<string>;

/**
 * Review one franking disclosure for this profile's own device.
 *
 * The caller passes the frozen `GET .../disclosure` ciphertext and wraps, the
 * `GET .../server-key` `wrapTargets.ownItems` roster and the report scope. Rust loads the sealed
 * profile, matches its agreement key against the roster, unwraps the report content key and
 * reviews the disclosure, so no private key crosses the boundary.
 *
 * The result is `{ "blocks": <blocks or null>, "verified": <verdict> }`, where the verdict is
 * `{ "ok": true }`, `{ "ok": false, "reason": "commit-mismatch" }`,
 * `{ "ok": false, "reason": "receipt-signature-invalid" }` or
 * `{ "ok": false, "reason": "unverifiable", "missing": [...] }`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::FrankingNoDeviceWrap`] when the roster carries no entry for this
 * profile or no wrap matches its device, [`FscpFacadeErrorCode::InvalidFrankingInput`] for a
 * malformed params object or server key, [`FscpFacadeErrorCode::FrankingReviewFailed`] when the
 * own wrap or the disclosure does not open, [`FscpFacadeErrorCode::ProfileNotStored`],
 * [`FscpFacadeErrorCode::InvalidSessionState`] and the sealed-store codes.
 */
export function fscp_review_franking_disclosure(params_json: string): Promise<string>;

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
 * Resolve the device material, then heal or create the server password backup.
 *
 * This is `syncFscpOnLogin`: the resolve followed by the ensure under one budget. The ensure's own
 * failures stay the soft `backupUploaded: false` + skip reason the TS catches; a publish or
 * retry-pending fault is awaited outside that catch in the kernel and therefore throws
 * [`FscpFacadeErrorCode::OrchestrationFailed`], exactly like the TS promise rejects.
 *
 * # Errors
 *
 * Throws the same codes as [`fscp_resolve_material`], plus
 * [`FscpFacadeErrorCode::OrchestrationFailed`] for a hard publish/retry-pending failure.
 */
export function fscp_sync_on_login(params_json: string): Promise<string>;

/**
 * Store the host transport callback of this JS realm (`setTransport` in the TS wrapper).
 *
 * The host callback takes the request JSON string and resolves with the response JSON string; see
 * [`super::fscp_transport`] for the frozen envelope. Called once at app start.
 */
export function fscp_transport_set(callback: Function): void;

/**
 * Remove the sealed `fscp.v2` envelope of `profileId` from the origin namespace.
 *
 * Used after the durable `open` for another owner failed: the namespace holds one envelope,
 * cryptographically bound to its owner, so a foreign document is dropped before the current
 * account opens an empty store (the v1 profile store resets on account switch the same way).
 *
 * # Errors
 *
 * Throws the `Store` code when IndexedDB is unavailable or the removal fails.
 */
export function fscp_v2_store_clear(profile_id: string): Promise<void>;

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
    readonly __wbg_fscpv2handle_free: (a: number, b: number) => void;
    readonly __wbg_signalscore_free: (a: number, b: number) => void;
    readonly applyShadowImport: (a: number, b: number) => any;
    readonly dryRunProductionImport: (a: number, b: number) => any;
    readonly fscp_abi_version: () => number;
    readonly fscp_bootstrap_key_backup_plaintext: (a: number, b: number) => any;
    readonly fscp_build_dm_envelope: (a: number, b: number) => any;
    readonly fscp_build_group_envelope: (a: number, b: number) => any;
    readonly fscp_build_organizer_envelope: (a: number, b: number) => any;
    readonly fscp_check_epoch: (a: number, b: number) => any;
    readonly fscp_create_key_backup: (a: number, b: number) => any;
    readonly fscp_create_recovery_backup: (a: number, b: number) => any;
    readonly fscp_dm_conversation_uuid: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly fscp_ensure_key_backup: (a: number, b: number) => any;
    readonly fscp_import_session_state: (a: number, b: number) => [number, number, number];
    readonly fscp_is_dm_wire: (a: number, b: number) => number;
    readonly fscp_is_group_wire: (a: number, b: number) => number;
    readonly fscp_is_organizer_wire: (a: number, b: number) => number;
    readonly fscp_open_dm_envelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number, number, number];
    readonly fscp_open_dm_envelope_unpinned: (a: number, b: number) => any;
    readonly fscp_open_group_envelope: (a: number, b: number) => any;
    readonly fscp_open_organizer_envelope: (a: number, b: number) => any;
    readonly fscp_plaintext_preview: (a: number, b: number) => [number, number, number, number];
    readonly fscp_profile_clear: (a: number, b: number) => any;
    readonly fscp_profile_clear_all: (a: number, b: number) => any;
    readonly fscp_profile_load: (a: number, b: number) => any;
    readonly fscp_profile_persist: (a: number, b: number) => any;
    readonly fscp_recovery_phrase_generate: () => [number, number, number, number];
    readonly fscp_recovery_phrase_normalize: (a: number, b: number) => [number, number];
    readonly fscp_recovery_phrase_validate: (a: number, b: number) => [number, number];
    readonly fscp_replay_gate_new: () => number;
    readonly fscp_resolve_material: (a: number, b: number) => any;
    readonly fscp_restore_key_backup: (a: number, b: number) => any;
    readonly fscp_restore_recovery_backup: (a: number, b: number) => any;
    readonly fscp_review_franking_disclosure: (a: number, b: number) => any;
    readonly fscp_safety_number: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly fscp_safety_number_v2: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number, p: number, q: number, r: number) => [number, number, number, number];
    readonly fscp_sync_on_login: (a: number, b: number) => any;
    readonly fscp_v2_store_clear: (a: number, b: number) => any;
    readonly fscpreplaygate_checkReplay: (a: number, b: number, c: number) => [number, number, number];
    readonly fscpreplaygate_recordRatchetPosition: (a: number, b: number, c: number) => [number, number];
    readonly fscpreplaygate_storedPlaintext: (a: number, b: number, c: number) => [number, number, number, number];
    readonly fscpreplaygate_version: (a: number) => number;
    readonly fscpsessionstate_buildDmEnvelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number) => [number, number, number, number];
    readonly fscpsessionstate_openDmEnvelope: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => [number, number, number, number];
    readonly fscpsessionstate_openDmEnvelopeGated: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number, number];
    readonly fscpsessionstate_persistSessionState: (a: number, b: number, c: number, d: number, e: number, f: any) => any;
    readonly fscpv2handle_active_device_bundle: (a: number) => [number, number, number, number];
    readonly fscpv2handle_apply_d2d_envelope: (a: number, b: number, c: number) => [number, number, number, number];
    readonly fscpv2handle_approve_device: (a: number, b: number, c: number) => [number, number, number, number];
    readonly fscpv2handle_bootstrap_discard: (a: number) => any;
    readonly fscpv2handle_bootstrap_epoch: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_device_bundle: (a: number) => [number, number, number, number];
    readonly fscpv2handle_ensure_material: (a: number, b: number, c: number) => [number, number, number, number];
    readonly fscpv2handle_establish_inbound: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_establish_outbound: (a: number, b: number, c: number, d: number, e: number) => any;
    readonly fscpv2handle_is_durable: (a: number) => number;
    readonly fscpv2handle_new: (a: number, b: number) => [number, number, number];
    readonly fscpv2handle_open: (a: number, b: number, c: number, d: number) => any;
    readonly fscpv2handle_own_plaintext: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_own_plaintext_for_wire: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_pending_device_bundle: (a: number) => [number, number, number, number];
    readonly fscpv2handle_persist: (a: number) => any;
    readonly fscpv2handle_prepare_d2d_target: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_receive_dm: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_receive_dm_checked: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_receive_dm_preview: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_restore_key_backup: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_retry_pending_send: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => any;
    readonly fscpv2handle_rotate_key_backup_passphrase: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_send_d2d_recovery: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_send_dm: (a: number, b: number, c: number) => any;
    readonly fscpv2handle_sign_device_proof: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly planShadowImport: (a: number, b: number) => [number, number, number, number];
    readonly signalscore_new: () => [number, number, number];
    readonly signalscore_runAttempt: (a: number, b: any) => any;
    readonly signalscore_setAuthorization: (a: number, b: number, c: number) => void;
    readonly signalscore_setBaseUrl: (a: number, b: number, c: number) => void;
    readonly stateAeadSelfCheck: () => any;
    readonly stateKeyringSelfCheck: () => any;
    readonly stateStoreSelfCheck: () => any;
    readonly fscp_transport_set: (a: any) => void;
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__wasm_bindgen_3f09ff2c0132503b___JsValue__true_: (a: number, b: number, c: any) => any;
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
