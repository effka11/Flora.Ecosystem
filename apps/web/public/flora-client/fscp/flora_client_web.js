/* @ts-self-types="./flora_client_web.d.ts" */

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
    static __wrap(ptr) {
        const obj = Object.create(FscpReplayGate.prototype);
        obj.__wbg_ptr = ptr;
        FscpReplayGateFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        FscpReplayGateFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_fscpreplaygate_free(ptr, 0);
    }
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
     * @param {string} replay_identity_json
     * @returns {number}
     */
    checkReplay(replay_identity_json) {
        const ptr0 = passStringToWasm0(replay_identity_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpreplaygate_checkReplay(this.__wbg_ptr, ptr0, len0);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return ret[0] >>> 0;
    }
    /**
     * Mark `(sessionId, dhPublic, n)` consumed without storing a plaintext.
     *
     * # Errors
     *
     * Throws [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed object.
     * @param {string} replay_identity_json
     */
    recordRatchetPosition(replay_identity_json) {
        const ptr0 = passStringToWasm0(replay_identity_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpreplaygate_recordRatchetPosition(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Stored plaintext JSON of an exact replay, or `null` when nothing is stored.
     *
     * # Errors
     *
     * Throws the same codes as [`Self::check_replay`]; a stored `messageUuid` with different
     * coordinates is a conflict, never an empty result.
     * @param {string} replay_identity_json
     * @returns {string | undefined}
     */
    storedPlaintext(replay_identity_json) {
        const ptr0 = passStringToWasm0(replay_identity_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpreplaygate_storedPlaintext(this.__wbg_ptr, ptr0, len0);
        if (ret[3]) {
            throw takeFromExternrefTable0(ret[2]);
        }
        let v2;
        if (ret[0] !== 0) {
            v2 = getStringFromWasm0(ret[0], ret[1]).slice();
            wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        }
        return v2;
    }
    /**
     * Mutation counter: bumped by every recorded verdict and never by a duplicate read.
     * @returns {number}
     */
    version() {
        const ret = wasm.fscpreplaygate_version(this.__wbg_ptr);
        return ret >>> 0;
    }
}
if (Symbol.dispose) FscpReplayGate.prototype[Symbol.dispose] = FscpReplayGate.prototype.free;

/**
 * In-memory FSCP session state imported from its opaque serialized form.
 *
 * The handle holds zeroizing key material and the profile record inside Rust; JavaScript receives a
 * wasm-bindgen pointer with methods and no fields. Key material travels only from the host into
 * wasm, and the only way state leaves this handle is the sealed envelope of
 * [`Self::persist_session_state`].
 */
export class FscpSessionState {
    static __wrap(ptr) {
        const obj = Object.create(FscpSessionState.prototype);
        obj.__wbg_ptr = ptr;
        FscpSessionStateFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        FscpSessionStateFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_fscpsessionstate_free(ptr, 0);
    }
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
     * @param {string} sender_user_uuid
     * @param {string} receiver_user_uuid
     * @param {string} receiver_agreement_public_key_base64_url
     * @param {string} body
     * @param {string} message_uuid
     * @param {string} message_key_id
     * @param {string} created_at
     * @returns {string}
     */
    buildDmEnvelope(sender_user_uuid, receiver_user_uuid, receiver_agreement_public_key_base64_url, body, message_uuid, message_key_id, created_at) {
        let deferred9_0;
        let deferred9_1;
        try {
            const ptr0 = passStringToWasm0(sender_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(receiver_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ptr2 = passStringToWasm0(receiver_agreement_public_key_base64_url, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len2 = WASM_VECTOR_LEN;
            const ptr3 = passStringToWasm0(body, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len3 = WASM_VECTOR_LEN;
            const ptr4 = passStringToWasm0(message_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len4 = WASM_VECTOR_LEN;
            const ptr5 = passStringToWasm0(message_key_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len5 = WASM_VECTOR_LEN;
            const ptr6 = passStringToWasm0(created_at, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len6 = WASM_VECTOR_LEN;
            const ret = wasm.fscpsessionstate_buildDmEnvelope(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4, ptr5, len5, ptr6, len6);
            var ptr8 = ret[0];
            var len8 = ret[1];
            if (ret[3]) {
                ptr8 = 0; len8 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred9_0 = ptr8;
            deferred9_1 = len8;
            return getStringFromWasm0(ptr8, len8);
        } finally {
            wasm.__wbindgen_free(deferred9_0, deferred9_1, 1);
        }
    }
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
     * @param {string} wire
     * @param {string} viewer_user_uuid
     * @param {string} expected_sender_user_uuid
     * @param {string | null | undefined} expected_sender_device_uuid
     * @param {boolean} allow_unsigned_legacy
     * @returns {string}
     */
    openDmEnvelope(wire, viewer_user_uuid, expected_sender_user_uuid, expected_sender_device_uuid, allow_unsigned_legacy) {
        let deferred6_0;
        let deferred6_1;
        try {
            const ptr0 = passStringToWasm0(wire, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(viewer_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ptr2 = passStringToWasm0(expected_sender_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len2 = WASM_VECTOR_LEN;
            var ptr3 = isLikeNone(expected_sender_device_uuid) ? 0 : passStringToWasm0(expected_sender_device_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len3 = WASM_VECTOR_LEN;
            const ret = wasm.fscpsessionstate_openDmEnvelope(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, allow_unsigned_legacy);
            var ptr5 = ret[0];
            var len5 = ret[1];
            if (ret[3]) {
                ptr5 = 0; len5 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred6_0 = ptr5;
            deferred6_1 = len5;
            return getStringFromWasm0(ptr5, len5);
        } finally {
            wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
        }
    }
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
     * @param {string} wire
     * @param {string} viewer_user_uuid
     * @param {string} expected_sender_user_uuid
     * @param {string | null | undefined} expected_sender_device_uuid
     * @param {boolean} allow_unsigned_legacy
     * @param {string | null | undefined} replay_identity_json
     * @param {FscpReplayGate} gate
     * @returns {string}
     */
    openDmEnvelopeGated(wire, viewer_user_uuid, expected_sender_user_uuid, expected_sender_device_uuid, allow_unsigned_legacy, replay_identity_json, gate) {
        let deferred7_0;
        let deferred7_1;
        try {
            const ptr0 = passStringToWasm0(wire, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(viewer_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ptr2 = passStringToWasm0(expected_sender_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len2 = WASM_VECTOR_LEN;
            var ptr3 = isLikeNone(expected_sender_device_uuid) ? 0 : passStringToWasm0(expected_sender_device_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len3 = WASM_VECTOR_LEN;
            var ptr4 = isLikeNone(replay_identity_json) ? 0 : passStringToWasm0(replay_identity_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len4 = WASM_VECTOR_LEN;
            _assertClass(gate, FscpReplayGate);
            const ret = wasm.fscpsessionstate_openDmEnvelopeGated(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, allow_unsigned_legacy, ptr4, len4, gate.__wbg_ptr);
            var ptr6 = ret[0];
            var len6 = ret[1];
            if (ret[3]) {
                ptr6 = 0; len6 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred7_0 = ptr6;
            deferred7_1 = len6;
            return getStringFromWasm0(ptr6, len6);
        } finally {
            wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
        }
    }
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
     * @param {string} owner_user_uuid
     * @param {string} profile_id
     * @param {Function} on_sealed
     * @returns {Promise<number>}
     */
    persistSessionState(owner_user_uuid, profile_id, on_sealed) {
        const ptr0 = passStringToWasm0(owner_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(profile_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ret = wasm.fscpsessionstate_persistSessionState(this.__wbg_ptr, ptr0, len0, ptr1, len1, on_sealed);
        return ret;
    }
}
if (Symbol.dispose) FscpSessionState.prototype[Symbol.dispose] = FscpSessionState.prototype.free;

/**
 * One owner-bound FCS-2 session handle for the browser artifact.
 *
 * Input and output cross the boundary as JSON strings; errors are the numeric
 * [`super::WebFscpV2FacadeErrorCode`].
 */
export class FscpV2Handle {
    static __wrap(ptr) {
        const obj = Object.create(FscpV2Handle.prototype);
        obj.__wbg_ptr = ptr;
        FscpV2HandleFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        FscpV2HandleFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_fscpv2handle_free(ptr, 0);
    }
    /**
     * Return the §3.2 active bundle with its full one-time pre-key pool as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     * @returns {string}
     */
    active_device_bundle() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.fscpv2handle_active_device_bundle(this.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * Open and atomically apply one §10.4 D2D recovery envelope.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     * @param {string} request_json
     * @returns {string}
     */
    apply_d2d_envelope(request_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.fscpv2handle_apply_d2d_envelope(this.__wbg_ptr, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    /**
     * Build and sign one §3.4 device approve v2 record; returns its six-field JSON body.
     *
     * # Errors
     *
     * Throws the `Approve`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     * @param {string} request_json
     * @returns {string}
     */
    approve_device(request_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.fscpv2handle_approve_device(this.__wbg_ptr, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    /**
     * Drop a persisted bootstrap attempt without touching the local history.
     *
     * # Errors
     *
     * Throws the `Bootstrap` code when the kernel refuses the owner or the vault fails, and
     * the `Store` code when the durable write fails.
     * @returns {Promise<void>}
     */
    bootstrap_discard() {
        const ret = wasm.fscpv2handle_bootstrap_discard(this.__wbg_ptr);
        return ret;
    }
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
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    bootstrap_epoch(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_bootstrap_epoch(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Return the §3.3 envelope copy of the stored device's active bundle as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     * @returns {string}
     */
    device_bundle() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.fscpv2handle_device_bundle(this.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * Generate (or return) the device material for `spec_json`.
     *
     * # Errors
     *
     * Throws the `Store`/`Material`/`Malformed` code.
     * @param {string} spec_json
     * @returns {string}
     */
    ensure_material(spec_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(spec_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.fscpv2handle_ensure_material(this.__wbg_ptr, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    /**
     * Answer one handshake and return the stored `sessionId`.
     *
     * # Errors
     *
     * Throws the same codes as [`Self::establish_outbound`].
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    establish_inbound(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_establish_inbound(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Establish the initiator side and return `{ sessionId, handshake }`.
     *
     * # Errors
     *
     * Throws the `Store`/`Session`/`Bundle`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
     * @param {string} bundle_json
     * @param {string | null} [recipient_one_time_pre_key_id]
     * @returns {Promise<string>}
     */
    establish_outbound(bundle_json, recipient_one_time_pre_key_id) {
        const ptr0 = passStringToWasm0(bundle_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        var ptr1 = isLikeNone(recipient_one_time_pre_key_id) ? 0 : passStringToWasm0(recipient_one_time_pre_key_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len1 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_establish_outbound(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        return ret;
    }
    /**
     * Whether this handle is durable ([`Self::open`]) rather than realm-local ([`Self::new`]).
     * @returns {boolean}
     */
    is_durable() {
        const ret = wasm.fscpv2handle_is_durable(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * Open an empty handle for `ownerUserUuid`.
     *
     * # Errors
     *
     * Throws the `Store` code when the owner normalizes to an empty string.
     * @param {string} owner_user_uuid
     */
    constructor(owner_user_uuid) {
        const ptr0 = passStringToWasm0(owner_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_new(ptr0, len0);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        this.__wbg_ptr = ret[0];
        FscpV2HandleFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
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
     * @param {string} profile_id
     * @param {string} owner_user_uuid
     * @returns {Promise<FscpV2Handle>}
     */
    static open(profile_id, owner_user_uuid) {
        const ptr0 = passStringToWasm0(profile_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(owner_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_open(ptr0, len0, ptr1, len1);
        return ret;
    }
    /**
     * The plaintext this handle sent as `messageUuid`, as the JSON record or `null`.
     *
     * `null` means "this device did not send it": the caller then opens the wire on the
     * receive path. The read never mutates the store.
     *
     * # Errors
     *
     * Throws the `Malformed` code for a non-UUID id.
     * @param {string} message_uuid
     * @returns {Promise<string | undefined>}
     */
    own_plaintext(message_uuid) {
        const ptr0 = passStringToWasm0(message_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_own_plaintext(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * The plaintext this handle sent for `wire`, as the JSON record or `null`.
     *
     * The 96-character index prefix is computed here from the exact wire, so the host never
     * slices the wire itself.
     *
     * # Errors
     *
     * Throws the same `Malformed` code as [`Self::own_plaintext`].
     * @param {string} wire
     * @returns {Promise<string | undefined>}
     */
    own_plaintext_for_wire(wire) {
        const ptr0 = passStringToWasm0(wire, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_own_plaintext_for_wire(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Return the §3.2 pending bundle with its full one-time pre-key pool as JSON.
     *
     * # Errors
     *
     * Throws the `Material`/`MissingDeviceMaterial` code.
     * @returns {string}
     */
    pending_device_bundle() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.fscpv2handle_pending_device_bundle(this.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * Seal the current state and write it at the next revision.
     *
     * # Errors
     *
     * Throws the `Store` code for a realm-local handle, a taken borrow, a state that cannot
     * be encoded, or a vault/DEK/AEAD failure.
     * @returns {Promise<void>}
     */
    persist() {
        const ret = wasm.fscpv2handle_persist(this.__wbg_ptr);
        return ret;
    }
    /**
     * Resolve and verify a §10.4 D2D target; returns `{ deviceUuid, deviceKeyId, fingerprintHex }`.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    prepare_d2d_target(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_prepare_d2d_target(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Gate, verify and decrypt one DM; returns `{ outcome, plaintextJson }`.
     *
     * # Errors
     *
     * Throws the `Store`/`Receive`/`Malformed`/`MissingDeviceMaterial` code.
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    receive_dm(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_receive_dm(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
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
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    receive_dm_checked(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_receive_dm_checked(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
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
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    receive_dm_preview(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_receive_dm_preview(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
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
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    restore_key_backup(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_restore_key_backup(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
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
     * @param {string} message_uuid
     * @param {string} outcome
     * @param {string} regenerated_message_uuid
     * @returns {Promise<string>}
     */
    retry_pending_send(message_uuid, outcome, regenerated_message_uuid) {
        const ptr0 = passStringToWasm0(message_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(outcome, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ptr2 = passStringToWasm0(regenerated_message_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len2 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_retry_pending_send(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2);
        return ret;
    }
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
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    rotate_key_backup_passphrase(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_rotate_key_backup_passphrase(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Build and sign one §10.4 D2D recovery envelope; returns the public envelope object.
     *
     * # Errors
     *
     * Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    send_d2d_recovery(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_send_d2d_recovery(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Build, sign and persist one DM; returns the exact `fscp2:` wire.
     *
     * # Errors
     *
     * Throws the `Store`/`Send`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
     * @param {string} request_json
     * @returns {Promise<string>}
     */
    send_dm(request_json) {
        const ptr0 = passStringToWasm0(request_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscpv2handle_send_dm(this.__wbg_ptr, ptr0, len0);
        return ret;
    }
    /**
     * Sign one canonical per-request device proof for the stored active device material.
     *
     * Returns `{ deviceUuid, timestampUnixSeconds, nonceBase64Url,
     * ed25519SignatureBase64Url, mlDsa65SignatureBase64Url }` as JSON.
     *
     * # Errors
     *
     * Throws the `MissingDeviceMaterial`/`Material`/`Malformed` code.
     * @param {string} method
     * @param {string} path_and_query
     * @returns {string}
     */
    sign_device_proof(method, path_and_query) {
        let deferred4_0;
        let deferred4_1;
        try {
            const ptr0 = passStringToWasm0(method, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(path_and_query, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ret = wasm.fscpv2handle_sign_device_proof(this.__wbg_ptr, ptr0, len0, ptr1, len1);
            var ptr3 = ret[0];
            var len3 = ret[1];
            if (ret[3]) {
                ptr3 = 0; len3 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred4_0 = ptr3;
            deferred4_1 = len3;
            return getStringFromWasm0(ptr3, len3);
        } finally {
            wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
        }
    }
}
if (Symbol.dispose) FscpV2Handle.prototype[Symbol.dispose] = FscpV2Handle.prototype.free;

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
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        SignalsCoreFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_signalscore_free(ptr, 0);
    }
    /**
     * Build the core with the web adapters.
     *
     * # Errors
     *
     * Throws when there is no browser `Window` (see [`CoreInitError`]).
     */
    constructor() {
        const ret = wasm.signalscore_new();
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        this.__wbg_ptr = ret[0];
        SignalsCoreFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * Run exactly one signals-stream attempt.
     *
     * `onEvent(eventName, dataJson)` is called for every SSE event of the attempt, in stream
     * order. The promise resolves with the driver's next step as JSON when the attempt ends (the
     * server closed the body or the read failed): see `super::outcome`. Scheduling the wait and
     * looping belong to the driver (`flora_client::SignalsStream::run_attempt` returns the delay
     * instead of sleeping), so a long-lived stream keeps this promise pending by design.
     * @param {Function} on_event
     * @returns {Promise<string>}
     */
    runAttempt(on_event) {
        const ret = wasm.signalscore_runAttempt(this.__wbg_ptr, on_event);
        return ret;
    }
    /**
     * Complete `Authorization` header value of the next attempt, or `undefined` to send none.
     *
     * The shell writes the scheme (`Bearer <token>`); this crate never interprets it.
     * @param {string | null} [authorization]
     */
    setAuthorization(authorization) {
        var ptr0 = isLikeNone(authorization) ? 0 : passStringToWasm0(authorization, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len0 = WASM_VECTOR_LEN;
        wasm.signalscore_setAuthorization(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * Base URL prepended to the contract path, or `undefined` for same-origin.
     *
     * Applies to the next attempt; the shell passes the value of
     * `resolveRealtimeStreamApiRoot()` here.
     * @param {string | null} [base_url]
     */
    setBaseUrl(base_url) {
        var ptr0 = isLikeNone(base_url) ? 0 : passStringToWasm0(base_url, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len0 = WASM_VECTOR_LEN;
        wasm.signalscore_setBaseUrl(this.__wbg_ptr, ptr0, len0);
    }
}
if (Symbol.dispose) SignalsCore.prototype[Symbol.dispose] = SignalsCore.prototype.free;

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
 * @param {string} input_json
 * @returns {Promise<string>}
 */
export function applyShadowImport(input_json) {
    const ptr0 = passStringToWasm0(input_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.applyShadowImport(ptr0, len0);
    return ret;
}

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
 * @param {string} input_json
 * @returns {Promise<string>}
 */
export function dryRunProductionImport(input_json) {
    const ptr0 = passStringToWasm0(input_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.dryRunProductionImport(ptr0, len0);
    return ret;
}

/**
 * ABI version of the FSCP JS facade.
 * @returns {number}
 */
export function fscp_abi_version() {
    const ret = wasm.fscp_abi_version();
    return ret >>> 0;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_bootstrap_key_backup_plaintext(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_bootstrap_key_backup_plaintext(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_build_dm_envelope(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_build_dm_envelope(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_build_group_envelope(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_build_group_envelope(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_build_organizer_envelope(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_build_organizer_envelope(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_check_epoch(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_check_epoch(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_create_key_backup(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_create_key_backup(ptr0, len0);
    return ret;
}

/**
 * Seal the stored profile into a recovery-phrase backup and return the payload JSON.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
 * [`FscpFacadeErrorCode::BackupBuildFailed`] and the storage codes of the sealed store.
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_create_recovery_backup(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_create_recovery_backup(ptr0, len0);
    return ret;
}

/**
 * `conversationUuid` of the 1:1 conversation of two users, in either order.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] when an id is not a UUID.
 * @param {string} owner_user_uuid
 * @param {string} peer_user_uuid
 * @returns {string}
 */
export function fscp_dm_conversation_uuid(owner_user_uuid, peer_user_uuid) {
    let deferred4_0;
    let deferred4_1;
    try {
        const ptr0 = passStringToWasm0(owner_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(peer_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_dm_conversation_uuid(ptr0, len0, ptr1, len1);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_ensure_key_backup(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_ensure_key_backup(ptr0, len0);
    return ret;
}

/**
 * Import the opaque serialized session state into an in-memory handle.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSessionState`] if the blob is not a decodable profile
 * record (bad JSON, non-canonical base64url, unexpected key length, partial device keys).
 * @param {string} serialized
 * @returns {FscpSessionState}
 */
export function fscp_import_session_state(serialized) {
    const ptr0 = passStringToWasm0(serialized, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_import_session_state(ptr0, len0);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return FscpSessionState.__wrap(ret[0]);
}

/**
 * Whether the payload is a `fscp1:` DM wire.
 * @param {string | null} [payload]
 * @returns {boolean}
 */
export function fscp_is_dm_wire(payload) {
    var ptr0 = isLikeNone(payload) ? 0 : passStringToWasm0(payload, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    var len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_is_dm_wire(ptr0, len0);
    return ret !== 0;
}

/**
 * Whether the payload is a `fscpg1:` group wire.
 * @param {string | null} [payload]
 * @returns {boolean}
 */
export function fscp_is_group_wire(payload) {
    var ptr0 = isLikeNone(payload) ? 0 : passStringToWasm0(payload, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    var len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_is_group_wire(ptr0, len0);
    return ret !== 0;
}

/**
 * Whether the payload is a `fscporg1:` organizer wire.
 * @param {string | null} [payload]
 * @returns {boolean}
 */
export function fscp_is_organizer_wire(payload) {
    var ptr0 = isLikeNone(payload) ? 0 : passStringToWasm0(payload, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    var len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_is_organizer_wire(ptr0, len0);
    return ret !== 0;
}

/**
 * Open one DM envelope from a serialized session state (one-shot variant of
 * [`FscpSessionState::open`]).
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidSessionState`] for a bad state and the decryption/sender
 * code of the failing step, as a JS number.
 * @param {string} wire
 * @param {string} session_state
 * @param {string} viewer_user_uuid
 * @param {string} expected_sender_user_uuid
 * @param {string | null | undefined} expected_sender_device_uuid
 * @param {boolean} allow_unsigned_legacy
 * @returns {string}
 */
export function fscp_open_dm_envelope(wire, session_state, viewer_user_uuid, expected_sender_user_uuid, expected_sender_device_uuid, allow_unsigned_legacy) {
    let deferred7_0;
    let deferred7_1;
    try {
        const ptr0 = passStringToWasm0(wire, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(session_state, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ptr2 = passStringToWasm0(viewer_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len2 = WASM_VECTOR_LEN;
        const ptr3 = passStringToWasm0(expected_sender_user_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len3 = WASM_VECTOR_LEN;
        var ptr4 = isLikeNone(expected_sender_device_uuid) ? 0 : passStringToWasm0(expected_sender_device_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len4 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_open_dm_envelope(ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4, allow_unsigned_legacy);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_open_dm_envelope_unpinned(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_open_dm_envelope_unpinned(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_open_group_envelope(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_open_group_envelope(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_open_organizer_envelope(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_open_organizer_envelope(ptr0, len0);
    return ret;
}

/**
 * Preview text of one message plaintext (`plaintextToPreview`).
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::MalformedPlaintext`] when the JSON is not a message plaintext.
 * @param {string} plaintext_json
 * @returns {string}
 */
export function fscp_plaintext_preview(plaintext_json) {
    let deferred3_0;
    let deferred3_1;
    try {
        const ptr0 = passStringToWasm0(plaintext_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_plaintext_preview(ptr0, len0);
        var ptr2 = ret[0];
        var len2 = ret[1];
        if (ret[3]) {
            ptr2 = 0; len2 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred3_0 = ptr2;
        deferred3_1 = len2;
        return getStringFromWasm0(ptr2, len2);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Remove the stored profile of `ownerUserUuid`; an owner that is empty after normalisation is a
 * silent no-op, exactly like `clearFscpMaterialForUser`.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and the storage
 * codes of the sealed store.
 * @param {string} params_json
 * @returns {Promise<void>}
 */
export function fscp_profile_clear(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_profile_clear(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<void>}
 */
export function fscp_profile_clear_all(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_profile_clear_all(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string | undefined>}
 */
export function fscp_profile_load(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_profile_load(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_profile_persist(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_profile_persist(ptr0, len0);
    return ret;
}

/**
 * Generate one 12-word recovery phrase from the platform entropy source.
 *
 * # Errors
 *
 * Throws [`FscpFacadeErrorCode::RandomUnavailable`] when the entropy source fails.
 * @returns {string}
 */
export function fscp_recovery_phrase_generate() {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.fscp_recovery_phrase_generate();
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Normalise a recovery phrase (lowercase, single spaces, trimmed).
 * @param {string} input
 * @returns {string}
 */
export function fscp_recovery_phrase_normalize(input) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ptr0 = passStringToWasm0(input, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_recovery_phrase_normalize(ptr0, len0);
        deferred2_0 = ret[0];
        deferred2_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Validate a recovery phrase the way `validateRecoveryPhrase` does.
 *
 * The result is data, not an error: `null` means the phrase is well-formed, and a string is the
 * exact UI message of the kernel for the first problem (empty input, wrong word count, a word
 * outside the wordlist). The message is rendered by the caller, so it crosses the boundary as a
 * value and never as a thrown code.
 * @param {string} input
 * @returns {string | undefined}
 */
export function fscp_recovery_phrase_validate(input) {
    const ptr0 = passStringToWasm0(input, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_recovery_phrase_validate(ptr0, len0);
    let v2;
    if (ret[0] !== 0) {
        v2 = getStringFromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v2;
}

/**
 * Fresh replay/freshness store for [`FscpSessionState::open_gated`].
 * @returns {FscpReplayGate}
 */
export function fscp_replay_gate_new() {
    const ret = wasm.fscp_replay_gate_new();
    return FscpReplayGate.__wrap(ret);
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_resolve_material(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_resolve_material(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_restore_key_backup(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_restore_key_backup(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_restore_recovery_backup(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_restore_recovery_backup(ptr0, len0);
    return ret;
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_review_franking_disclosure(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_review_franking_disclosure(ptr0, len0);
    return ret;
}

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
 * @param {string} key_epoch_id
 * @param {string} conversation_uuid
 * @param {string} identity_public_key_a
 * @param {string} identity_public_key_b
 * @returns {string}
 */
export function fscp_safety_number(key_epoch_id, conversation_uuid, identity_public_key_a, identity_public_key_b) {
    let deferred6_0;
    let deferred6_1;
    try {
        const ptr0 = passStringToWasm0(key_epoch_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(conversation_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ptr2 = passStringToWasm0(identity_public_key_a, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len2 = WASM_VECTOR_LEN;
        const ptr3 = passStringToWasm0(identity_public_key_b, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len3 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_safety_number(ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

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
 * @param {string} conversation_uuid
 * @param {string} user_uuid_a
 * @param {string} key_epoch_id_a
 * @param {string} ed25519_public_key_a
 * @param {string} ml_dsa65_public_key_a
 * @param {string} user_uuid_b
 * @param {string} key_epoch_id_b
 * @param {string} ed25519_public_key_b
 * @param {string} ml_dsa65_public_key_b
 * @returns {string}
 */
export function fscp_safety_number_v2(conversation_uuid, user_uuid_a, key_epoch_id_a, ed25519_public_key_a, ml_dsa65_public_key_a, user_uuid_b, key_epoch_id_b, ed25519_public_key_b, ml_dsa65_public_key_b) {
    let deferred11_0;
    let deferred11_1;
    try {
        const ptr0 = passStringToWasm0(conversation_uuid, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passStringToWasm0(user_uuid_a, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len1 = WASM_VECTOR_LEN;
        const ptr2 = passStringToWasm0(key_epoch_id_a, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len2 = WASM_VECTOR_LEN;
        const ptr3 = passStringToWasm0(ed25519_public_key_a, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len3 = WASM_VECTOR_LEN;
        const ptr4 = passStringToWasm0(ml_dsa65_public_key_a, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len4 = WASM_VECTOR_LEN;
        const ptr5 = passStringToWasm0(user_uuid_b, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len5 = WASM_VECTOR_LEN;
        const ptr6 = passStringToWasm0(key_epoch_id_b, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len6 = WASM_VECTOR_LEN;
        const ptr7 = passStringToWasm0(ed25519_public_key_b, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len7 = WASM_VECTOR_LEN;
        const ptr8 = passStringToWasm0(ml_dsa65_public_key_b, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len8 = WASM_VECTOR_LEN;
        const ret = wasm.fscp_safety_number_v2(ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4, ptr5, len5, ptr6, len6, ptr7, len7, ptr8, len8);
        var ptr10 = ret[0];
        var len10 = ret[1];
        if (ret[3]) {
            ptr10 = 0; len10 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred11_0 = ptr10;
        deferred11_1 = len10;
        return getStringFromWasm0(ptr10, len10);
    } finally {
        wasm.__wbindgen_free(deferred11_0, deferred11_1, 1);
    }
}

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
 * @param {string} params_json
 * @returns {Promise<string>}
 */
export function fscp_sync_on_login(params_json) {
    const ptr0 = passStringToWasm0(params_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_sync_on_login(ptr0, len0);
    return ret;
}

/**
 * Store the host transport callback of this JS realm (`setTransport` in the TS wrapper).
 *
 * The host callback takes the request JSON string and resolves with the response JSON string; see
 * [`super::fscp_transport`] for the frozen envelope. Called once at app start.
 * @param {Function} callback
 */
export function fscp_transport_set(callback) {
    wasm.fscp_transport_set(callback);
}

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
 * @param {string} profile_id
 * @returns {Promise<void>}
 */
export function fscp_v2_store_clear(profile_id) {
    const ptr0 = passStringToWasm0(profile_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.fscp_v2_store_clear(ptr0, len0);
    return ret;
}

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
 * @param {string} input_json
 * @returns {string}
 */
export function planShadowImport(input_json) {
    let deferred3_0;
    let deferred3_1;
    try {
        const ptr0 = passStringToWasm0(input_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.planShadowImport(ptr0, len0);
        var ptr2 = ret[0];
        var len2 = ret[1];
        if (ret[3]) {
            ptr2 = 0; len2 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred3_0 = ptr2;
        deferred3_1 = len2;
        return getStringFromWasm0(ptr2, len2);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Browser self-check of the adapter: generate → seal → open → wrong-AAD rejection.
 *
 * Exported for the `fscp` profile so the cutover can be exercised without a Rust test runner
 * (WebCrypto needs a real browser). Returns a small JSON object; never returns key material.
 *
 * # Errors
 *
 * Throws a message when WebCrypto is unavailable or the round-trip fails.
 * @returns {Promise<string>}
 */
export function stateAeadSelfCheck() {
    const ret = wasm.stateAeadSelfCheck();
    return ret;
}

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
 * @returns {Promise<string>}
 */
export function stateKeyringSelfCheck() {
    const ret = wasm.stateKeyringSelfCheck();
    return ret;
}

/**
 * Browser self-check of the store: seal → write → read → open → stale write → remove.
 *
 * Exported for the `fscp` profile so the IndexedDB path can be exercised without a Rust test
 * runner. Returns a small JSON object; never returns key material or plaintext.
 *
 * # Errors
 *
 * Throws a message when IndexedDB/WebCrypto is unavailable or a step fails.
 * @returns {Promise<string>}
 */
export function stateStoreSelfCheck() {
    const ret = wasm.stateStoreSelfCheck();
    return ret;
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg___wbindgen_boolean_get_fa956cfa2d1bd751: function(arg0) {
            const v = arg0;
            const ret = typeof(v) === 'boolean' ? v : undefined;
            return isLikeNone(ret) ? 0xFFFFFF : ret ? 1 : 0;
        },
        __wbg___wbindgen_is_function_1ff95bcc5517c252: function(arg0) {
            const ret = typeof(arg0) === 'function';
            return ret;
        },
        __wbg___wbindgen_is_null_ea9085d691f535d3: function(arg0) {
            const ret = arg0 === null;
            return ret;
        },
        __wbg___wbindgen_is_object_a27215656b807791: function(arg0) {
            const val = arg0;
            const ret = typeof(val) === 'object' && val !== null;
            return ret;
        },
        __wbg___wbindgen_is_undefined_c05833b95a3cf397: function(arg0) {
            const ret = arg0 === undefined;
            return ret;
        },
        __wbg___wbindgen_string_get_b0ca35b86a603356: function(arg0, arg1) {
            const obj = arg1;
            const ret = typeof(obj) === 'string' ? obj : undefined;
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32(arg0 + 4 * 1, len1, true);
            getDataViewMemory0().setInt32(arg0 + 4 * 0, ptr1, true);
        },
        __wbg___wbindgen_throw_344f42d3211c4765: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbg__wbg_cb_unref_fffb441def202758: function(arg0) {
            arg0._wbg_cb_unref();
        },
        __wbg_body_18c9f2ac15ead4b2: function(arg0) {
            const ret = arg0.body;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_call_8a2dd23819f8a60a: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.call(arg1);
            return ret;
        }, arguments); },
        __wbg_call_a6e5c5dce5018821: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.call(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_call_e3b662382210db98: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.call(arg1, arg2, arg3);
            return ret;
        }, arguments); },
        __wbg_contains_72b3d3ec2e94729e: function(arg0, arg1, arg2) {
            const ret = arg0.contains(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_createObjectStore_ff668af6e79f0433: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.createObjectStore(getStringFromWasm0(arg1, arg2));
            return ret;
        }, arguments); },
        __wbg_crypto_29a13c24f21f7c72: function() { return handleError(function (arg0) {
            const ret = arg0.crypto;
            return ret;
        }, arguments); },
        __wbg_decrypt_beffd62d32dfd2ac: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            const ret = arg0.decrypt(arg1, arg2, getArrayU8FromWasm0(arg3, arg4));
            return ret;
        }, arguments); },
        __wbg_delete_e7e50168de5ef96e: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.delete(arg1);
            return ret;
        }, arguments); },
        __wbg_encrypt_e5b8f6e6306e1edf: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            const ret = arg0.encrypt(arg1, arg2, getArrayU8FromWasm0(arg3, arg4));
            return ret;
        }, arguments); },
        __wbg_extractable_8b9ecad52c0b0b3b: function(arg0) {
            const ret = arg0.extractable;
            return ret;
        },
        __wbg_fetch_6ecc661950e58d49: function(arg0, arg1) {
            const ret = arg0.fetch(arg1);
            return ret;
        },
        __wbg_fscpv2handle_new: function(arg0) {
            const ret = FscpV2Handle.__wrap(arg0);
            return ret;
        },
        __wbg_generateKey_bd3b6d19d7d161d8: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.generateKey(arg1, arg2 !== 0, arg3);
            return ret;
        }, arguments); },
        __wbg_getRandomValues_4d75c4f1f63e1972: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.getRandomValues(getArrayU8FromWasm0(arg1, arg2));
            return ret;
        }, arguments); },
        __wbg_getReader_7455d080fa48369b: function(arg0) {
            const ret = arg0.getReader();
            return ret;
        },
        __wbg_get_78f252d074a84d0b: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.get(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_get_cefddcaffca4fbb7: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.get(arg1);
            return ret;
        }, arguments); },
        __wbg_get_done_670108eb06ecbe46: function(arg0) {
            const ret = arg0.done;
            return isLikeNone(ret) ? 0xFFFFFF : ret ? 1 : 0;
        },
        __wbg_get_value_f465f5be30aa0963: function(arg0) {
            const ret = arg0.value;
            return ret;
        },
        __wbg_indexedDB_c7dd741e3b661da5: function() { return handleError(function (arg0) {
            const ret = arg0.indexedDB;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_instanceof_CryptoKey_fe4356820192d6c1: function(arg0) {
            let result;
            try {
                result = arg0 instanceof CryptoKey;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_IdbDatabase_1cc734ba1b040dd7: function(arg0) {
            let result;
            try {
                result = arg0 instanceof IDBDatabase;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Promise_4cb210c0b8f8c959: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Promise;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Response_c8b64b2256f01bec: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Response;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Window_05ba1ee4f6781663: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Window;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_length_1f0964f4a5e2c6d8: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_log_d267660666346fb3: function(arg0) {
            console.log(arg0);
        },
        __wbg_navigator_99621db14b3f1099: function(arg0) {
            const ret = arg0.navigator;
            return ret;
        },
        __wbg_new_0d809930cd1354c6: function() { return handleError(function () {
            const ret = new Headers();
            return ret;
        }, arguments); },
        __wbg_new_32b398fb48b6d94a: function() {
            const ret = new Array();
            return ret;
        },
        __wbg_new_aec3e25493d729fe: function(arg0, arg1) {
            try {
                var state0 = {a: arg0, b: arg1};
                var cb0 = (arg0, arg1) => {
                    const a = state0.a;
                    state0.a = 0;
                    try {
                        return wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_(a, state0.b, arg0, arg1);
                    } finally {
                        state0.a = a;
                    }
                };
                const ret = new Promise(cb0);
                return ret;
            } finally {
                state0.a = 0;
            }
        },
        __wbg_new_cd45aabdf6073e84: function(arg0) {
            const ret = new Uint8Array(arg0);
            return ret;
        },
        __wbg_new_da52cf8fe3429cb2: function() {
            const ret = new Object();
            return ret;
        },
        __wbg_new_from_slice_77cdfb7977362f3c: function(arg0, arg1) {
            const ret = new Uint8Array(getArrayU8FromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_new_typed_1824d93f294193e5: function(arg0, arg1) {
            try {
                var state0 = {a: arg0, b: arg1};
                var cb0 = (arg0, arg1) => {
                    const a = state0.a;
                    state0.a = 0;
                    try {
                        return wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_(a, state0.b, arg0, arg1);
                    } finally {
                        state0.a = a;
                    }
                };
                const ret = new Promise(cb0);
                return ret;
            } finally {
                state0.a = 0;
            }
        },
        __wbg_new_with_str_and_init_d95cbe11ce28e65e: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = new Request(getStringFromWasm0(arg0, arg1), arg2);
            return ret;
        }, arguments); },
        __wbg_now_86c0d4ba3fa605b8: function() {
            const ret = Date.now();
            return ret;
        },
        __wbg_objectStoreNames_146ab25540bff6db: function(arg0) {
            const ret = arg0.objectStoreNames;
            return ret;
        },
        __wbg_objectStore_d5f47956b6c741e3: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.objectStore(getStringFromWasm0(arg1, arg2));
            return ret;
        }, arguments); },
        __wbg_ok_acc5e3fb89668864: function(arg0) {
            const ret = arg0.ok;
            return ret;
        },
        __wbg_open_72e5234a49d5f85d: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.open(getStringFromWasm0(arg1, arg2), arg3 >>> 0);
            return ret;
        }, arguments); },
        __wbg_prototypesetcall_4770620bbe4688a0: function(arg0, arg1, arg2) {
            Uint8Array.prototype.set.call(getArrayU8FromWasm0(arg0, arg1), arg2);
        },
        __wbg_push_d2ae3af0c1217ae6: function(arg0, arg1) {
            const ret = arg0.push(arg1);
            return ret;
        },
        __wbg_put_a368805e3dcab3a7: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.put(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_queueMicrotask_0ab5b2d2393e99b9: function(arg0) {
            const ret = arg0.queueMicrotask;
            return ret;
        },
        __wbg_queueMicrotask_6a09b7bc46549209: function(arg0) {
            queueMicrotask(arg0);
        },
        __wbg_read_8afa15f12a160ef8: function(arg0) {
            const ret = arg0.read();
            return ret;
        },
        __wbg_resolve_2191a4dfe481c25b: function(arg0) {
            const ret = Promise.resolve(arg0);
            return ret;
        },
        __wbg_result_2b1294a2bf8dc773: function() { return handleError(function (arg0) {
            const ret = arg0.result;
            return ret;
        }, arguments); },
        __wbg_setTimeout_cfa2cf195c3738db: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.setTimeout(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_set_0de9c62c23d04ad5: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.set(getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
        }, arguments); },
        __wbg_set_8535240470bf2500: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = Reflect.set(arg0, arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_set_headers_headers_e9597ebd6f9308ab: function(arg0, arg1) {
            arg0.headers = arg1;
        },
        __wbg_set_method_5532d59b92d76467: function(arg0, arg1, arg2) {
            arg0.method = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_onerror_3488a474171ed56d: function(arg0, arg1) {
            arg0.onerror = arg1;
        },
        __wbg_set_onsuccess_cd0c3642a2873e66: function(arg0, arg1) {
            arg0.onsuccess = arg1;
        },
        __wbg_set_onupgradeneeded_7b2cf4ba1c57e655: function(arg0, arg1) {
            arg0.onupgradeneeded = arg1;
        },
        __wbg_sign_1b8fb33c8d16115e: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            const ret = arg0.sign(arg1, arg2, getArrayU8FromWasm0(arg3, arg4));
            return ret;
        }, arguments); },
        __wbg_static_accessor_GLOBAL_4ef717fb391d88b7: function() {
            const ret = typeof global === 'undefined' ? null : global;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_GLOBAL_THIS_8d1badc68b5a74f4: function() {
            const ret = typeof globalThis === 'undefined' ? null : globalThis;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_SELF_146583524fe1469b: function() {
            const ret = typeof self === 'undefined' ? null : self;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_WINDOW_f2829a2234d7819e: function() {
            const ret = typeof window === 'undefined' ? null : window;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_status_c45b3b9b3033184a: function(arg0) {
            const ret = arg0.status;
            return ret;
        },
        __wbg_subtle_ed1dfcaede24af07: function(arg0) {
            const ret = arg0.subtle;
            return ret;
        },
        __wbg_then_16d107c451e9905d: function(arg0, arg1, arg2) {
            const ret = arg0.then(arg1, arg2);
            return ret;
        },
        __wbg_then_6ec10ae38b3e92f7: function(arg0, arg1) {
            const ret = arg0.then(arg1);
            return ret;
        },
        __wbg_transaction_d911d96b4b0af154: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.transaction(getStringFromWasm0(arg1, arg2), __wbindgen_enum_IdbTransactionMode[arg3]);
            return ret;
        }, arguments); },
        __wbg_unwrapKey_7f32e612ac2d8584: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9) {
            const ret = arg0.unwrapKey(getStringFromWasm0(arg1, arg2), getArrayU8FromWasm0(arg3, arg4), arg5, arg6, arg7, arg8 !== 0, arg9);
            return ret;
        }, arguments); },
        __wbg_verify_16aa8fc26f4f3f51: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6) {
            const ret = arg0.verify(arg1, arg2, getArrayU8FromWasm0(arg3, arg4), getArrayU8FromWasm0(arg5, arg6));
            return ret;
        }, arguments); },
        __wbg_wrapKey_cb64bf2c797c8a9f: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5) {
            const ret = arg0.wrapKey(getStringFromWasm0(arg1, arg2), arg3, arg4, arg5);
            return ret;
        }, arguments); },
        __wbindgen_cast_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 3, ret: Externref, inner_ret: Some(Externref) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__wasm_bindgen_3f09ff2c0132503b___JsValue__true_);
            return ret;
        },
        __wbindgen_cast_0000000000000002: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 456, ret: Result(Unit), inner_ret: Some(Result(Unit)) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_);
            return ret;
        },
        __wbindgen_cast_0000000000000003: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [], shim_idx: 8, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke_______true_);
            return ret;
        },
        __wbindgen_cast_0000000000000004: function(arg0) {
            // Cast intrinsic for `F64 -> Externref`.
            const ret = arg0;
            return ret;
        },
        __wbindgen_cast_0000000000000005: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            const offset = table.grow(4);
            table.set(0, undefined);
            table.set(offset + 0, undefined);
            table.set(offset + 1, null);
            table.set(offset + 2, true);
            table.set(offset + 3, false);
        },
    };
    return {
        __proto__: null,
        "./flora_client_web_bg.js": import0,
    };
}

function wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke_______true_(arg0, arg1) {
    wasm.wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke_______true_(arg0, arg1);
}

function wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__wasm_bindgen_3f09ff2c0132503b___JsValue__true_(arg0, arg1, arg2) {
    const ret = wasm.wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__wasm_bindgen_3f09ff2c0132503b___JsValue__true_(arg0, arg1, arg2);
    return ret;
}

function wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_(arg0, arg1, arg2) {
    const ret = wasm.wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_(arg0, arg1, arg2);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

function wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_(arg0, arg1, arg2, arg3) {
    wasm.wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_62a80c85e673eda4___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_(arg0, arg1, arg2, arg3);
}


const __wbindgen_enum_IdbTransactionMode = ["readonly", "readwrite", "versionchange", "readwriteflush", "cleanup"];
const FscpReplayGateFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_fscpreplaygate_free(ptr, 1));
const FscpSessionStateFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_fscpsessionstate_free(ptr, 1));
const FscpV2HandleFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_fscpv2handle_free(ptr, 1));
const SignalsCoreFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_signalscore_free(ptr, 1));

function addToExternrefTable0(obj) {
    const idx = wasm.__externref_table_alloc();
    wasm.__wbindgen_externrefs.set(idx, obj);
    return idx;
}

function _assertClass(instance, klass) {
    if (!(instance instanceof klass)) {
        throw new Error(`expected instance of ${klass.name}`);
    }
}

const CLOSURE_DTORS = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(state => wasm.__wbindgen_destroy_closure(state.a, state.b));

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

function getStringFromWasm0(ptr, len) {
    return decodeText(ptr >>> 0, len);
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function handleError(f, args) {
    try {
        return f.apply(this, args);
    } catch (e) {
        const idx = addToExternrefTable0(e);
        wasm.__wbindgen_exn_store(idx);
    }
}

function isLikeNone(x) {
    return x === undefined || x === null;
}

function makeMutClosure(arg0, arg1, f) {
    const state = { a: arg0, b: arg1, cnt: 1 };
    const real = (...args) => {

        // First up with a closure we increment the internal reference
        // count. This ensures that the Rust closure environment won't
        // be deallocated while we're invoking it.
        state.cnt++;
        const a = state.a;
        state.a = 0;
        try {
            return f(a, state.b, ...args);
        } finally {
            state.a = a;
            real._wbg_cb_unref();
        }
    };
    real._wbg_cb_unref = () => {
        if (--state.cnt === 0) {
            wasm.__wbindgen_destroy_closure(state.a, state.b);
            state.a = 0;
            CLOSURE_DTORS.unregister(state);
        }
    };
    CLOSURE_DTORS.register(real, state, state);
    return real;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(ptr, len) {
    numBytesDecoded += len;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
        cachedTextDecoder.decode();
        numBytesDecoded = len;
    }
    return cachedTextDecoder.decode(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedDataViewMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = module.ok && expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;


    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('flora_client_web_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
