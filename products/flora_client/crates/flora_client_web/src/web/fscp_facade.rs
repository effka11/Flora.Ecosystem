#![forbid(unsafe_code)]
//! Wasm FSCP facade: the opaque session handle, the DM send/open path, sealed persistence and the
//! FCS-2 replay gate.
//!
//! The browser artifact needs a JS surface for the FSCP kernel: `packages/flora_client_core/src/fscp`
//! re-exported the TypeScript SoT and `flora-client-web` exposed no FSCP export at all
//! (`documents/plan/p6_3a_inventory.md` §4.2). This module is that surface, behind `fscp` plus
//! `bindings`:
//!
//! | Export | Kind | Purpose |
//! | --- | --- | --- |
//! | [`fscp_abi_version`] | function | ABI version the JS wrappers pin |
//! | [`fscp_import_session_state`] | function | parse the serialized profile into an opaque [`FscpSessionState`] |
//! | [`FscpSessionState::open`] | method | open one DM envelope addressed to the account |
//! | [`FscpSessionState::build_dm_envelope`] | method | build a signed v1 DM wire from the imported state |
//! | [`FscpSessionState::persist_session_state`] | method | seal the profile; the JS callback receives ciphertext only |
//! | [`FscpSessionState::open_gated`] | method | gated read: a replay/freshness store is consulted before any decrypt |
//! | [`fscp_open_dm_envelope`] | function | one-shot open from a serialized state |
//! | [`fscp_safety_number`] | function | safety number v1 (lowercase hex) |
//! | [`fscp_safety_number_v2`] | function | safety number v2 (`fcs2`: SHA-512, 128 lowercase hex, both identity/epoch pairs) |
//! | [`fscp_replay_gate_new`] | function | replay/freshness store handle for the gated read |
//! | [`FscpReplayGate`] | handle | `checkReplay`, `storedPlaintext`, `recordRatchetPosition`, `version` |
//! | [`fscp_profile_load`] | function | public summary of the sealed profile, or `undefined` (the TS facade maps it to `null`) |
//! | [`fscp_profile_persist`] | function | validate one profile record and seal it into the store |
//! | [`fscp_profile_clear`] | function | clear the stored profile of one owner |
//! | [`fscp_create_key_backup`] / [`fscp_restore_key_backup`] | functions | sealed password backup of the stored profile, and its restore |
//! | [`fscp_bootstrap_key_backup_plaintext`] | function | public projection of the bootstrap backup plaintext |
//! | [`fscp_create_recovery_backup`] / [`fscp_restore_recovery_backup`] | functions | sealed recovery-phrase backup, and its restore |
//! | [`fscp_recovery_phrase_generate`] / [`fscp_recovery_phrase_normalize`] / [`fscp_recovery_phrase_validate`] | functions | recovery-phrase helpers |
//! | [`fscp_build_dm_envelope`] | function | key-free DM build from the stored profile (`messageBody` xor `messagePayload`) |
//! | [`fscp_open_dm_envelope_unpinned`] | function | unpinned DM read for list preview / thread warm |
//! | [`fscp_build_group_envelope`] / [`fscp_open_group_envelope`] / [`fscp_is_group_wire`] | functions | FSCP-G v1 group wire |
//! | [`fscp_build_organizer_envelope`] / [`fscp_open_organizer_envelope`] / [`fscp_is_organizer_wire`] | functions | FSCP-ORG v1 organizer wire |
//! | [`fscp_plaintext_preview`] | function | preview text of one message plaintext |
//! | [`fscp_dm_conversation_uuid`] | function | `conversationUuid` of a 1:1 conversation |
//! | [`fscp_is_dm_wire`] | function | `fscp1:` wire guard |
//! | [`fscp_transport_set`] | function | store the host transport callback (`bindings` only) |
//! | [`fscp_resolve_material`] | function | full device resolve over the host transport; public status JSON |
//! | [`fscp_sync_on_login`] | function | resolve, then heal/create the server backup; public status JSON |
//! | [`fscp_ensure_key_backup`] | function | create/heal the server password backup from the stored profile |
//! | [`fscp_check_epoch`] | function | `POST` the FSCP epoch check and return the answer envelope |
//! | [`fscp_review_franking_disclosure`] | function | own-device wrap selection over the stored profile, then the reviewer disclosure verdict |
//!
//! # ABI rules
//!
//! - **Key material travels only JS→wasm.** [`fscp_import_session_state`] and
//!   [`fscp_profile_persist`] accept the serialized `FscpProfileRecord` the host has already
//!   unsealed, which is the only import direction; no call returns key bytes, a key field or a
//!   state blob to JavaScript. The handle is a wasm-bindgen pointer with methods and no getters, and
//!   its `Debug` is redacted. [`FscpSessionState::persist_session_state`] serializes the record
//!   inside Rust, seals it through [`WebFscpKeyStorage`] (a non-extractable AES-256-GCM DEK that
//!   never leaves WebCrypto) and hands the JS callback the sealed `ClientStateEnvelope` only.
//! - **The store-backed entries read the store, not JavaScript.** They take
//!   `(ownerUserUuid, profileId)` plus ids and plaintext; Rust loads the sealed profile, derives
//!   every key and returns JSON. [`fscp_profile_persist`] is the import-side writer that stores a
//!   record the host already unsealed, exactly like [`fscp_import_session_state`]. The two restore
//!   entries decrypt the backup *inside* Rust, rebuild the profile and persist it, so the backup
//!   plaintext never crosses the boundary either: they return the public summary plus a revision.
//! - **Errors are stable numbers.** Every fallible export maps its failure onto a
//!   [`FscpFacadeErrorCode`] discriminant and throws it as a JS number, so no Rust, libsodium or
//!   localised message crosses the boundary and the caller can branch on the code.
//! - **No crypto here.** Wire assembly, decryption, signature verification, RKE unwrap, Argon2id
//!   and the safety-number hash stay in `fscp-client` / `fscp-crypto`; this module routes bytes,
//!   injects the platform entropy source and maps categories. The at-rest AEAD is the adapter's in
//!   [`super::state`], and the key is a `CryptoKey` handle this module never inspects.
//!
//! # Transport-free slice (`W2c1b-security`, ABI 3)
//!
//! The entries from [`fscp_profile_load`] down give the TypeScript layer a transport-free Rust path
//! for profile material, password/recovery backups, the recovery-phrase helpers, the
//! DM/group/organizer wires and the plaintext preview, all over the sealed store. Switching the
//! `@flora/client-core/fscp` subpath itself and rewiring its consumers is the next step
//! (`documents/plan/p6_3a_inventory.md` §5.3 step 3); this module only publishes the operations. The DM
//! builder accepts one plaintext source — `messageBody` for a single text block or
//! `messagePayload` for a raw object (blocks, reply, media) — and a text-only call produces the same
//! bytes as the handle method. [`fscp_open_dm_envelope_unpinned`] serves the list preview and
//! the thread warm-up only: thread rendering keeps the pinned read, which checks the sender.
//!
//! # FCS-2 gate
//!
//! [`FscpReplayGate`] is the facade's replay/freshness store: the two §5.3/§6.5 duplicate keys, the
//! three verdicts and the stored result of an accepted message. [`FscpSessionState::open_gated`]
//! consults it **before** decrypting, refuses to run without it, and returns the stored verdict for
//! an exact duplicate without touching the store or the wire. The v1 entry
//! ([`FscpSessionState::open`]) is unchanged: the facade has no dual-read, and nothing in
//! `/messages` calls the gated entry yet — wiring the v2 parse and the send path belongs to
//! `FCS2-5a`, which also owns the `fcs2` feature of this crate
//! (`documents/plan/implementation_plan.md` `FCS2-5a`, review item R40).
//!
//! # FCS-2 v2 surface (`fcs2`)
//!
//! The crate's `fcs2` feature is a passthrough to `fscp-client/fcs2` (which enables
//! `fscp-core/fcs2` and `fscp-crypto/fcs2`), so the v2 kernel compiles into the artifact without
//! touching the v1 paths. Only the safety number v2 crosses the boundary here: it covers both
//! `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` identity pairs of `fscp_v2.md` §9, and
//! [`fscp_safety_number_v2`] is compiled only with `fcs2`. The v2 envelope read/send entries stay
//! out of this module until the `/messages` rewire.
//!
//! # Transport-bound orchestration (ABI 4)
//!
//! [`fscp_resolve_material`], [`fscp_sync_on_login`], [`fscp_ensure_key_backup`] and
//! [`fscp_check_epoch`] drive the real `flora-client-fscp` orchestration over the single JS
//! transport seam of [`super::fscp_transport`]. The host owns the origin, the path, the access token,
//! CSRF and the timeout; Rust sends one operation name plus a JSON payload and receives one JSON
//! envelope. No entry of this block returns a private key, a state blob or a backup plaintext: the
//! material is read from the sealed store, used inside Rust and reported only as a public
//! projection (`status`, `failureClass`, device/epoch ids, public halves, read flags).
//!
//! A missing host callback is [`FscpFacadeErrorCode::TransportNotConfigured`] and it is checked
//! before the entry parses params or opens the sealed store; an answer that is not the frozen
//! envelope is [`FscpFacadeErrorCode::TransportResponseInvalid`] and can only be detected after the
//! exchange. A server-side failure stays the soft terminal status the
//! orchestration reports, exactly like the TS `catch`
//! ([`flora_client_fscp::restore_failure_result`]), so the caller never has to parse a message.
//!
//! Two web-surface constraints shape the module:
//!
//! - **No preview-key surface.** A web device publishes `previewKey: null` and receives a generic
//!   push (`fscp_v2.md` §14, D28/D39), so this module stores no preview key and no server-preview
//!   path; [`fscp_plaintext_preview`] is the local text preview of one already-decrypted plaintext.
//!   `tools/fscp_harness/goldens/device_bundle_v2.json` is the wire form the web
//!   device publishes.
//! - **No plaintext key storage.** The only persistence is [`FscpSessionState::persist_session_state`],
//!   which seals the profile through [`WebFscpKeyStorage`]; nothing here reads or writes
//!   `localStorage`/`sessionStorage`, and no entry returns key bytes or a state blob (D38).
//!
//! The exact user-facing decrypt-failure text is owned by the TS layer
//! (`fscpDecryptErrorText` in `packages/flora_client_core/src/fscp/wasm.ts`): Rust throws the
//! numeric code and never a localised string (`fscp_v2.md` §16).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;

use flora_client_fscp::{
    Clock, E2eApi, FscpBootstrapError, FscpBootstrapResult, FscpEnsureError, FscpEnsureOptions,
    FscpEnsureOutcome, FscpEnsurePorts, FscpKeyMaterialError, FscpLocalMaterial, FscpProfileRecord,
    FscpReadSnapshot, FscpResolveOptions, FscpResolvePorts, FscpRetryOptions,
    FscpSyncOnLoginOptions, FscpSyncPorts, KeyBackupPlaintext, KeyStorage, OwnerSerializer, Rng,
    Sleeper, TransportError, bootstrap_plaintext_from_local_material, clear_fscp_material_for_user,
    create_fscp_deadline, device_agreement_public_key_base64_url,
    device_signing_public_key_base64_url, ensure_key_backup_on_server, load_fscp_local_material,
    normalize_owner, resolve_fscp_material_on_device, restore_failure_result,
    restore_local_material_from_backup_plaintext, sync_fscp_on_login,
};
use flora_client_state::ClientStateEnvelope;
#[cfg(feature = "fcs2")]
use fscp_client::v2::{
    SafetyNumberError, SafetyNumberIdentityV2, SafetyNumberV2, safety_number_v2,
};
use fscp_client::{
    BuildFscpGroupWireEnvelopeParams, BuildFscpOrganizerWireEnvelopeParams,
    BuildFscpWireEnvelopeParams, CreateKeyBackupParams, CreateRecoveryBackupParams,
    DecryptFscpGroupWireEnvelopeParams, DecryptFscpOrganizerWireEnvelopeParams,
    DecryptFscpWireEnvelopeParams, EnvelopeBuildError, FSCP_FRANKING_MAX_OWN_ITEM_ROWS,
    FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS, FSCP_FRANKING_MAX_UUID_CHARS,
    FSCP_FRANKING_MAX_WRAP_ROWS, FrankingComplaintMissingFieldV1, FrankingReviewError,
    FrankingReviewOwnItem, FrankingReviewParams, FrankingReviewResult, FrankingReviewVerdict,
    FrankingReviewWrapRef, FscpBackupError, FscpBackupErrorKind, FscpDecryptFailureCategory,
    FscpGroupRecipientInput, FscpOrganizerNormalizeFallback, FscpWireClock,
    GroupEnvelopeBuildError, KEY_BACKUP_KDF_MAX_ITERATIONS, KEY_BACKUP_KDF_MAX_MEMORY_KIB,
    KEY_BACKUP_KDF_MIN_ITERATIONS, KEY_BACKUP_KDF_MIN_MEMORY_KIB,
    KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS, KdfOverrides, OrganizerEnvelopeBuildError,
    RecoveryBackupPayload, SafetyNumberInputV1, agreement_public_key_base64_url,
    build_fscp_group_wire_envelope, build_fscp_organizer_wire_envelope, build_fscp_wire_envelope,
    compute_safety_number_v1, create_key_backup, create_recovery_backup,
    decode_agreement_public_key_bytes, decrypt_fscp_group_wire_envelope,
    decrypt_fscp_organizer_wire_envelope, decrypt_fscp_wire_envelope_detailed, decrypt_key_backup,
    decrypt_recovery_backup, dm_conversation_uuid, generate_recovery_phrase,
    is_fscp_group_wire_payload, is_fscp_organizer_wire_payload, is_fscp_wire_payload,
    local_material_from_profile_record, normalize_fscp_message_plaintext,
    normalize_recovery_phrase, parse_key_backup_payload, plaintext_to_preview,
    profile_record_from_local_material, review_franking_disclosure, validate_recovery_phrase,
};
use fscp_crypto::BOOTSTRAP_KEY_EPOCH_ID;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::franking::{
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
};
use fscp_crypto::random::SecureRandom;
use serde_json::{Map, Value};
use uuid::Uuid;
use wasm_bindgen::JsValue;

use super::clock::WebClock;
use super::fscp::{
    WebFscpKeyStorage, WebFscpStorageError, WebLocksExecutor, WebSecureRandom, WebSleeper,
};
use super::fscp_transport::{JsTransport, WebE2eApi};
use super::rng::WebRng;

/// ABI version of the FSCP JS facade.
///
/// Bumped whenever an export changes shape incompatibly; the TS wrappers
/// (`packages/flora_client_core/src/fscp/wasm.ts`) pin the same number and refuse to load a
/// module that reports anything else.
///
/// v2 adds the send path, sealed persistence, the gated read and the replay-gate handle, and
/// extends the frozen code table to 22.
///
/// v3 adds the transport-free profile surface: the sealed-profile load/persist/clear trio, the
/// password and recovery-phrase backups, the recovery-phrase helpers, the key-free DM builder and
/// the unpinned DM read, group and organizer wires, the plaintext preview, the DM conversation id
/// and the three wire guards. It extends the frozen code table to 32.
///
/// v4 adds the transport seam: the host callback setter and the four orchestration entries
/// (resolve, login sync, key-backup ensure and the epoch check) that drive
/// `flora-client-fscp` over it. It extends the frozen code table to 35.
///
/// v5 adds [`fscp_profile_clear_all`]: the origin namespace is shared by accounts, while a sealed
/// profile is AAD-bound to its owner, so a second account drops the previous document and migrates
/// its own vault record. No code or wire changes.
///
/// v6 adds [`fscp_review_franking_disclosure`]: the reviewer matches the stored profile's agreement
/// key against `wrapTargets.ownItems`, unwraps its own disclosure wrap and returns the blocks plus
/// the verdict, so no agreement private key reaches JavaScript. It extends the frozen code table to
/// 38.
pub const FSCP_FACADE_ABI_VERSION: u32 = 6;

/// Stable failure codes of the FSCP facade.
///
/// The discriminants are the numbers thrown across the wasm boundary and mirrored by
/// `FSCP_FACADE_ERROR_CODES` in the TS facade. They are frozen: renumbering is an ABI break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
#[non_exhaustive]
pub enum FscpFacadeErrorCode {
    /// The serialized session state is not a decodable profile record.
    InvalidSessionState = 1,
    /// The sealed envelope (or the profile record) could not be serialized.
    SessionStateSerialization = 2,
    /// The wire does not start with `fscp1:`.
    NotFscpWire = 3,
    /// The wire is not `fscp1:base64url(JSON)` with a `recipients` array.
    MalformedEnvelope = 4,
    /// The envelope carries no signing key (downgrade to unsigned legacy).
    SignatureMissing = 5,
    /// The detached Ed25519 signature did not verify.
    SignatureInvalid = 6,
    /// No RKE row is addressed to the viewing user.
    NoRecipientEntry = 7,
    /// The recipient key envelope did not unwrap (key mismatch or tampering).
    RkeUnwrapFailed = 8,
    /// The message body AEAD did not decrypt (key/AAD mismatch or tampering).
    BodyDecryptFailed = 9,
    /// The decrypted body is not a valid message plaintext.
    MalformedPlaintext = 10,
    /// The envelope sender does not match the expected sender context.
    SenderMismatch = 11,
    /// A safety-number identity key is not 32 bytes of unpadded base64url.
    InvalidSafetyNumberInput = 12,
    /// A build input is not a UUID, a 32-byte agreement key or a non-empty timestamp.
    InvalidEnvelopeInput = 13,
    /// The imported material carries no usable Ed25519 signing seed.
    SigningKeyUnavailable = 14,
    /// The kernel refused to assemble the wire (entropy, RKE or serialization).
    EnvelopeBuildFailed = 15,
    /// The sealed writer could not run (IndexedDB, WebCrypto or envelope format).
    SealedStateUnavailable = 16,
    /// The stored sealed profile does not authenticate for this owner: refuse, never overwrite.
    ForeignSealedState = 17,
    /// The gated read was called without a replay/freshness store.
    ReplayStoreRequired = 18,
    /// A `messageUuid` is stored with different ratchet coordinates.
    ReplayIdentityConflict = 19,
    /// The replay identity is not the expected five-field JSON object.
    InvalidReplayIdentity = 20,
    /// The owner id is empty after normalisation.
    InvalidOwner = 21,
    /// A v2 safety-number identity is not a UUID pair, a 32-byte Ed25519 key and a 1952-byte
    /// ML-DSA-65 key, or both identities carry the same signing keys.
    InvalidSafetyNumberV2Input = 22,
    /// No sealed profile is stored for the owner in this origin namespace.
    ProfileNotStored = 23,
    /// The backup payload JSON is not a parseable key or recovery backup payload.
    InvalidBackupPayload = 24,
    /// Backup AEAD authentication failed: a wrong password/phrase or a tampered body, which the
    /// design makes indistinguishable.
    BackupAuthFailed = 25,
    /// The payload authenticated but its structure, plaintext or epoch-set commitment is wrong.
    BackupMalformed = 26,
    /// Argon2id could not run with the payload's parameters on this device.
    BackupKdfFailed = 27,
    /// The kernel refused to build the sealed backup (entropy, KDF parameters, AEAD or the
    /// plaintext serialization).
    BackupBuildFailed = 28,
    /// The platform entropy source failed.
    RandomUnavailable = 29,
    /// A group roster, an organizer state or an organizer revision violates its v1 contract.
    InvalidBuildInput = 30,
    /// The params JSON is not the expected camelCase object.
    InvalidParams = 31,
    /// The authenticated backup belongs to another account than the requested owner.
    BackupOwnerMismatch = 32,
    /// The host never configured the JS transport (`fscp_transport_set`), or this artifact was
    /// built without the `bindings` seam. Every transport-bound entry fails closed with it before
    /// it reads the sealed store.
    TransportNotConfigured = 33,
    /// The host answered something that is not the frozen response envelope (non-JSON text, a
    /// missing `ok`, an unknown error name, a status outside `u16`) or threw/rejected instead of
    /// answering. A host-integration fault, never folded into a soft status.
    TransportResponseInvalid = 34,
    /// The orchestration reported a hard failure the caller must handle: a publish, an ensure or a
    /// retry-pending transport error, or a malformed server key. The TS layer rejects its promise at
    /// these points; it is never a soft `transient_error` status.
    OrchestrationFailed = 35,
    /// No `ownItems` entry matches this profile's agreement key, or no disclosure wrap is addressed
    /// to the matched device: the report cannot be reviewed on this device.
    FrankingNoDeviceWrap = 36,
    /// The franking review params are not the expected camelCase object, exceed the review
    /// input caps, or the server franking public key is not 32 bytes of canonical base64url.
    InvalidFrankingInput = 37,
    /// The own disclosure wrap did not unwrap for this profile, or the disclosure did not open for
    /// the recovered report key.
    FrankingReviewFailed = 38,
}

impl FscpFacadeErrorCode {
    /// The numeric value thrown across the wasm boundary.
    #[must_use]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Verdict of the inbound replay gate: not seen before, continue.
pub const FSCP_REPLAY_VERDICT_FRESH: u32 = 0;
/// Verdict of the inbound replay gate: exact duplicate with a stored result.
pub const FSCP_REPLAY_VERDICT_EXACT_STORED_REPLAY: u32 = 1;
/// Verdict of the inbound replay gate: position already consumed, no stored result.
pub const FSCP_REPLAY_VERDICT_DUPLICATE_WITHOUT_STORED_RESULT: u32 = 2;

/// Map a decryption failure category onto the frozen facade code.
fn decrypt_code(category: FscpDecryptFailureCategory) -> FscpFacadeErrorCode {
    match category {
        FscpDecryptFailureCategory::NotFscpWire => FscpFacadeErrorCode::NotFscpWire,
        FscpDecryptFailureCategory::MalformedEnvelope => FscpFacadeErrorCode::MalformedEnvelope,
        FscpDecryptFailureCategory::SignatureMissing => FscpFacadeErrorCode::SignatureMissing,
        FscpDecryptFailureCategory::SignatureInvalid => FscpFacadeErrorCode::SignatureInvalid,
        FscpDecryptFailureCategory::NoRecipientEntry => FscpFacadeErrorCode::NoRecipientEntry,
        FscpDecryptFailureCategory::RkeUnwrapFailed => FscpFacadeErrorCode::RkeUnwrapFailed,
        FscpDecryptFailureCategory::BodyDecryptFailed => FscpFacadeErrorCode::BodyDecryptFailed,
        FscpDecryptFailureCategory::MalformedPlaintext => FscpFacadeErrorCode::MalformedPlaintext,
        // `FscpDecryptFailureCategory` is non-exhaustive: a category this facade does not know yet
        // is a malformed envelope for the caller.
        _ => FscpFacadeErrorCode::MalformedEnvelope,
    }
}

/// Map a wire-build failure onto the frozen facade code.
fn build_code(error: &EnvelopeBuildError) -> FscpFacadeErrorCode {
    match error {
        // A parsed profile record always carries a 64-byte signing key, so this arm is defensive:
        // it exists so a material without a seed fails closed instead of signing with another key.
        EnvelopeBuildError::SigningKeyTooShort => FscpFacadeErrorCode::SigningKeyUnavailable,
        _ => FscpFacadeErrorCode::EnvelopeBuildFailed,
    }
}

/// Map a sealed-store failure onto the frozen facade code.
fn storage_code(error: &WebFscpStorageError) -> FscpFacadeErrorCode {
    match error {
        WebFscpStorageError::Unreadable | WebFscpStorageError::Corrupt => {
            FscpFacadeErrorCode::ForeignSealedState
        }
        WebFscpStorageError::State(_)
        | WebFscpStorageError::Platform(_)
        | WebFscpStorageError::Crypto(_) => FscpFacadeErrorCode::SealedStateUnavailable,
    }
}

/// Throw one stable code as a JS number.
fn js_error(code: FscpFacadeErrorCode) -> JsValue {
    JsValue::from_f64(f64::from(code.code()))
}

/// Compare a wire principal (user or device id) with the caller's expectation.
fn same_principal(actual: &str, expected: &str) -> bool {
    actual.trim().eq_ignore_ascii_case(expected.trim())
}

/// Decode one identity public key of the safety-number preimage.
fn decode_identity_key(value: &str) -> Result<[u8; 32], FscpFacadeErrorCode> {
    let bytes = base64url::decode(value.trim())
        .map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberInput)?;
    <[u8; 32]>::try_from(bytes).map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberInput)
}

/// Parse a wire id; the caller supplies ids, the facade never guesses them.
fn parse_wire_uuid(value: &str) -> Result<Uuid, FscpFacadeErrorCode> {
    Uuid::parse_str(value.trim()).map_err(|_| FscpFacadeErrorCode::InvalidEnvelopeInput)
}

/// Read context of one inbound DM: who views it and which sender the caller pins.
struct InboundDm<'a> {
    wire: &'a str,
    viewer_user_uuid: &'a str,
    expected_sender_user_uuid: &'a str,
    expected_sender_device_uuid: Option<&'a str>,
    allow_unsigned_legacy: bool,
}

/// Open one DM envelope and verify the sender context.
fn open_dm(
    material: &FscpLocalMaterial,
    inbound: &InboundDm<'_>,
) -> Result<String, FscpFacadeErrorCode> {
    let opened = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: inbound.wire,
        viewer_user_uuid: inbound.viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
        allow_unsigned_legacy: inbound.allow_unsigned_legacy,
    })
    .map_err(|error| decrypt_code(error.category()))?;

    let envelope = &opened.envelope;
    if !same_principal(
        &envelope.sender_user_uuid,
        inbound.expected_sender_user_uuid,
    ) {
        return Err(FscpFacadeErrorCode::SenderMismatch);
    }
    if let Some(expected_device) = inbound.expected_sender_device_uuid
        && !same_principal(&envelope.sender_device_uuid, expected_device)
    {
        return Err(FscpFacadeErrorCode::SenderMismatch);
    }

    serde_json::to_string(&opened.plaintext).map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)
}

/// Explicit inputs of the v1 DM builder.
///
/// Every field is caller-supplied: the facade reads no ambient clock and generates no ids, so the
/// wire it signs is reproducible from the same arguments. `body` and `payload` are exclusive: a
/// text body becomes one text block, a payload is sealed as-is (blocks, reply, media).
#[derive(Clone)]
struct DmEnvelopeInput<'a> {
    sender_user_uuid: &'a str,
    receiver_user_uuid: &'a str,
    receiver_agreement_public_key_base64_url: &'a str,
    body: Option<&'a str>,
    payload: Option<&'a Value>,
    message_uuid: &'a str,
    message_key_id: &'a str,
    created_at: &'a str,
}

/// Build a signed v1 DM wire with the kernel builder.
///
/// The entropy source is injected, so the same material and inputs produce the same wire only when
/// the caller also passes a deterministic source (tests do; the browser export uses
/// [`WebSecureRandom`]).
fn build_dm_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    input: &DmEnvelopeInput<'_>,
) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    let created_at = input.created_at.trim();
    if created_at.is_empty() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    // Exactly one plaintext source: a text body or a caller-built payload, never both and never
    // neither. The kernel would silently prefer the payload, so the facade refuses the ambiguity.
    if input.body.is_some() == input.payload.is_some() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    let receiver_agreement_public_key =
        decode_agreement_public_key_bytes(input.receiver_agreement_public_key_base64_url)
            .map_err(|_| FscpFacadeErrorCode::InvalidEnvelopeInput)?;

    build_fscp_wire_envelope(
        rng,
        &FscpWireClock {
            message_uuid: parse_wire_uuid(input.message_uuid)?,
            message_key_id: parse_wire_uuid(input.message_key_id)?,
            created_at: created_at.to_owned(),
        },
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: parse_wire_uuid(input.sender_user_uuid)?,
            receiver_user_uuid: parse_wire_uuid(input.receiver_user_uuid)?,
            sender_agreement_private_key: *material.agreement_private_key(),
            sender_signing_private_key: material.signing_private_key().to_vec(),
            receiver_agreement_public_key,
            message_body: input.body.map(str::to_owned),
            message_payload: input.payload.cloned(),
            // Franking stays off until its three-step activation (`documents/security/franking.md`
            // activation section); enabling it changes the wire.
            emit_frank_tag: false,
        },
    )
    .map_err(|error| build_code(&error))
}

/// Safety number v1 from base64url identity public keys.
fn safety_number_hex(
    key_epoch_id: &str,
    conversation_uuid: &str,
    identity_public_key_a: &str,
    identity_public_key_b: &str,
) -> Result<String, FscpFacadeErrorCode> {
    Ok(compute_safety_number_v1(&SafetyNumberInputV1 {
        key_epoch_id: key_epoch_id.to_owned(),
        conversation_uuid: conversation_uuid.to_owned(),
        identity_public_key_a: decode_identity_key(identity_public_key_a)?,
        identity_public_key_b: decode_identity_key(identity_public_key_b)?,
    }))
}

/// Parse one UUID of the v2 safety-number inputs.
#[cfg(feature = "fcs2")]
fn parse_safety_uuid(value: &str) -> Result<Uuid, FscpFacadeErrorCode> {
    Uuid::parse_str(value.trim()).map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberV2Input)
}

/// Decode one ML-DSA-65 identity public key of the v2 safety-number preimage.
///
/// The length rule stays in the kernel ([`SafetyNumberError::MlDsaKeyLength`]); this helper only
/// rejects what is not unpadded base64url.
#[cfg(feature = "fcs2")]
fn decode_ml_dsa65_identity_key(value: &str) -> Result<Vec<u8>, FscpFacadeErrorCode> {
    base64url::decode(value.trim()).map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberV2Input)
}

/// Map a kernel safety-number rejection onto the frozen facade code.
#[cfg(feature = "fcs2")]
fn safety_number_v2_code(error: SafetyNumberError) -> FscpFacadeErrorCode {
    match error {
        SafetyNumberError::MlDsaKeyLength | SafetyNumberError::IdenticalSigningKeys => {
            FscpFacadeErrorCode::InvalidSafetyNumberV2Input
        }
        // `SafetyNumberError` is non-exhaustive: a future rejection of the same input family
        // keeps the same code instead of inventing a new one here.
        _ => FscpFacadeErrorCode::InvalidSafetyNumberV2Input,
    }
}

/// Safety number v2 over both identity/epoch pairs (`fscp_v2.md` §9).
///
/// The facade takes the pairs from the caller and only routes bytes: the preimage, its key ordering
/// and the SHA-512 stay in [`fscp_client::v2::safety_number_v2`]. Argument order is irrelevant — the
/// kernel orders the identities by Ed25519 key memcmp, then by ML-DSA-65 key memcmp.
#[cfg(feature = "fcs2")]
#[allow(clippy::too_many_arguments)]
// The nine scalars are the wire of this entry: one conversation id plus two identity pairs.
// A JSON bag would move the parse back into Rust for no gain, and the TS wrapper already
// validates nothing it cannot read.
fn safety_number_v2_value(
    conversation_uuid: &str,
    user_uuid_a: &str,
    key_epoch_id_a: &str,
    ed25519_public_key_a: &str,
    ml_dsa65_public_key_a: &str,
    user_uuid_b: &str,
    key_epoch_id_b: &str,
    ed25519_public_key_b: &str,
    ml_dsa65_public_key_b: &str,
) -> Result<SafetyNumberV2, FscpFacadeErrorCode> {
    let first = SafetyNumberIdentityV2 {
        user_uuid: parse_safety_uuid(user_uuid_a)?,
        key_epoch_id: parse_safety_uuid(key_epoch_id_a)?,
        ed25519_public_key: decode_identity_key(ed25519_public_key_a)
            .map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberV2Input)?,
        ml_dsa_65_public_key: decode_ml_dsa65_identity_key(ml_dsa65_public_key_a)?,
    };
    let second = SafetyNumberIdentityV2 {
        user_uuid: parse_safety_uuid(user_uuid_b)?,
        key_epoch_id: parse_safety_uuid(key_epoch_id_b)?,
        ed25519_public_key: decode_identity_key(ed25519_public_key_b)
            .map_err(|_| FscpFacadeErrorCode::InvalidSafetyNumberV2Input)?,
        ml_dsa_65_public_key: decode_ml_dsa65_identity_key(ml_dsa65_public_key_b)?,
    };
    safety_number_v2(&parse_safety_uuid(conversation_uuid)?, &first, &second)
        .map_err(safety_number_v2_code)
}

/// State of a stored v2 safety-number verification re-checked against the current number.
///
/// The number binds both `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` pairs, so an account identity
/// or epoch change (`fscp_v2.md` §9: a new identity/epoch resets the verified state) surfaces as a
/// different number. Comparing only the Ed25519 halves would miss the epoch change; the host
/// therefore compares the numbers.
#[cfg(feature = "fcs2")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyNumberVerificationV2 {
    /// The current number equals the verified one: keep the verified state.
    Verified,
    /// The number changed: reset the verified state and show the key-change warning.
    KeyChanged,
}

/// Re-check a stored v2 safety-number verification.
///
/// Pure and host-side: the facade stores no verified state, so the caller passes the number it
/// stored when the user marked the conversation verified and the number it just computed. An
/// empty stored value is not a verification and must be handled by the caller before this call.
#[cfg(feature = "fcs2")]
#[must_use]
pub fn safety_number_v2_verification(
    verified_hex: &str,
    current_hex: &str,
) -> SafetyNumberVerificationV2 {
    if verified_hex.trim() == current_hex.trim() {
        SafetyNumberVerificationV2::Verified
    } else {
        SafetyNumberVerificationV2::KeyChanged
    }
}

/// Sealed writer the facade persists the profile through.
///
/// Implemented by [`WebFscpKeyStorage`] in the browser: it owns the revision (`client_state_envelope.md`
/// §2), the non-extractable DEK and the IndexedDB slot. Tests inject a double, so the sealing contract
/// — record in, sealed envelope out, nothing else — runs without WebCrypto.
pub trait FscpStateSealer {
    /// Seal `record` for `owner_norm` and persist it, returning the sealed envelope.
    fn seal_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> impl Future<Output = Result<ClientStateEnvelope, FscpFacadeErrorCode>>;
}

impl FscpStateSealer for WebFscpKeyStorage {
    async fn seal_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<ClientStateEnvelope, FscpFacadeErrorCode> {
        // Read/decide/write must be exclusive across documents: a persist and a restore of the same
        // owner in two tabs would otherwise race the revision and lose one write.
        let executor = WebLocksExecutor;
        executor
            .run(owner_norm, || async {
                self.seal_profile_record(owner_norm, record)
                    .await
                    .map_err(|error| storage_code(&error))
            })
            .await
    }
}

/// Seal the handle's profile and serialize the result for the host.
///
/// The record is the only plaintext input and the sealed envelope is the only output: the caller
/// receives a header (`kind`/`revision`/`keyId`/`aead`/`nonce`) and ciphertext.
async fn persist_sealed_record<S>(
    state: &FscpSessionState,
    owner_user_uuid: &str,
    sealer: &mut S,
) -> Result<(String, u64), FscpFacadeErrorCode>
where
    S: FscpStateSealer,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpFacadeErrorCode::InvalidOwner);
    }
    let envelope = sealer.seal_profile(&owner_norm, &state.record).await?;
    let sealed_json = serde_json::to_string(&envelope)
        .map_err(|_| FscpFacadeErrorCode::SessionStateSerialization)?;
    Ok((sealed_json, envelope.revision))
}

/// In-memory FSCP session state imported from its opaque serialized form.
///
/// The handle holds zeroizing key material and the profile record inside Rust; JavaScript receives a
/// wasm-bindgen pointer with methods and no fields. Key material travels only from the host into
/// wasm, and the only way state leaves this handle is the sealed envelope of
/// [`Self::persist_session_state`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub struct FscpSessionState {
    record: FscpProfileRecord,
    material: FscpLocalMaterial,
}

impl fmt::Debug for FscpSessionState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FscpSessionState(<redacted>)")
    }
}

impl FscpSessionState {
    /// Parse the serialized profile record and derive its key material.
    fn parse(serialized: &str) -> Result<Self, FscpFacadeErrorCode> {
        let record: FscpProfileRecord = serde_json::from_str(serialized)
            .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
        let material = local_material_from_profile_record(&record)
            .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
        Ok(Self { record, material })
    }
}

#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
impl FscpSessionState {
    /// Open one DM envelope addressed to the viewer and check the expected sender.
    ///
    /// `expected_sender_user_uuid` is required: an empty or different value fails closed with
    /// [`FscpFacadeErrorCode::SenderMismatch`]. `expected_sender_device_uuid` is optional and is
    /// checked when present. The successful result is the plaintext JSON
    /// (`FscpMessagePlaintext`, camelCase).
    ///
    /// # Errors
    ///
    /// Throws the [`FscpFacadeErrorCode`] of the failing step as a JS number.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = openDmEnvelope)
    )]
    pub fn open(
        &self,
        wire: &str,
        viewer_user_uuid: &str,
        expected_sender_user_uuid: &str,
        expected_sender_device_uuid: Option<String>,
        allow_unsigned_legacy: bool,
    ) -> Result<String, JsValue> {
        open_dm(
            &self.material,
            &InboundDm {
                wire,
                viewer_user_uuid,
                expected_sender_user_uuid,
                expected_sender_device_uuid: expected_sender_device_uuid.as_deref(),
                allow_unsigned_legacy,
            },
        )
        .map_err(js_error)
    }

    /// Build a signed v1 DM wire from this state, the two ids and the plaintext body.
    ///
    /// The receiver's agreement public key is an input: the caller reads the published
    /// `UserE2ePublicKey` and passes it as unpadded base64url, so the facade never derives another
    /// account's key. `message_uuid`, `message_key_id` and `created_at` are inputs as well — the
    /// facade reads no ambient clock and generates no ids.
    ///
    /// # Errors
    ///
    /// Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] for a malformed id, key or timestamp,
    /// [`FscpFacadeErrorCode::SigningKeyUnavailable`] when the material has no signing seed, and
    /// [`FscpFacadeErrorCode::EnvelopeBuildFailed`] when the kernel refuses the inputs.
    #[allow(clippy::too_many_arguments)]
    // The wire inputs stay explicit: a JSON bag would move them behind a parse the caller
    // already validated, and the frozen v1 builder takes each one separately.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = buildDmEnvelope)
    )]
    pub fn build_dm_envelope(
        &self,
        sender_user_uuid: &str,
        receiver_user_uuid: &str,
        receiver_agreement_public_key_base64_url: &str,
        body: &str,
        message_uuid: &str,
        message_key_id: &str,
        created_at: &str,
    ) -> Result<String, JsValue> {
        build_dm_wire(
            &mut WebSecureRandom,
            &self.material,
            &DmEnvelopeInput {
                sender_user_uuid,
                receiver_user_uuid,
                receiver_agreement_public_key_base64_url,
                body: Some(body),
                payload: None,
                message_uuid,
                message_key_id,
                created_at,
            },
        )
        .map_err(js_error)
    }

    /// Seal the imported profile with the origin's profile DEK and hand the ciphertext to JS.
    ///
    /// `on_sealed(sealedEnvelopeJson)` receives the `ClientStateEnvelope` of the profile kind: the
    /// header plus AES-256-GCM ciphertext, never the DEK, the record or any base64 key. The
    /// revision is read from the stored envelope through [`WebFscpKeyStorage`], so a second call
    /// re-seals at a higher revision, and a stored profile that does not authenticate for
    /// `owner_user_uuid` is refused with [`FscpFacadeErrorCode::ForeignSealedState`] instead of
    /// being overwritten. The promise resolves with the revision it wrote.
    ///
    /// # Errors
    ///
    /// Throws [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
    /// [`FscpFacadeErrorCode::ForeignSealedState`] for a foreign or corrupt stored profile,
    /// [`FscpFacadeErrorCode::SealedStateUnavailable`] when the sealed writer cannot run, and
    /// [`FscpFacadeErrorCode::SessionStateSerialization`] when the envelope cannot be serialized.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = persistSessionState)
    )]
    pub async fn persist_session_state(
        &self,
        owner_user_uuid: String,
        profile_id: String,
        on_sealed: js_sys::Function,
    ) -> Result<u32, JsValue> {
        let mut storage = WebFscpKeyStorage::open(&profile_id)
            .await
            .map_err(|error| js_error(storage_code(&error)))?;
        let (sealed_json, revision) = persist_sealed_record(self, &owner_user_uuid, &mut storage)
            .await
            .map_err(js_error)?;
        on_sealed
            .call1(&JsValue::NULL, &JsValue::from_str(&sealed_json))
            .map_err(|_| js_error(FscpFacadeErrorCode::SealedStateUnavailable))?;
        Ok(u32::try_from(revision).unwrap_or(u32::MAX))
    }

    /// Gated read of one DM envelope: consult the replay store before any decrypt.
    ///
    /// The gate is mandatory: a call without it throws
    /// [`FscpFacadeErrorCode::ReplayStoreRequired`] and never touches the wire. A fresh wire is
    /// decrypted and its result recorded; an exact duplicate returns the stored plaintext without
    /// decrypting and without mutating the gate; a position-only duplicate returns the duplicate
    /// verdict with no plaintext. The result is the verdict JSON
    /// (`{"verdict":"fresh"|"exact_stored_replay"|"duplicate_without_stored_result","plaintext":…}`).
    ///
    /// `replay_identity_json` is the caller's parse of the two §5.3/§6.5 duplicate keys
    /// (`senderDeviceUuid`, `messageUuid`, `sessionId`, `dhPublicBase64Url`, `ratchetN`). Deriving
    /// them from a v2 envelope needs the `fcs2` kernel and is `FCS2-5a` wiring; the entry itself is
    /// the pure gate surface and is not on any production read path.
    ///
    /// # Errors
    ///
    /// Throws [`FscpFacadeErrorCode::ReplayStoreRequired`] without a store or identity,
    /// [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed identity,
    /// [`FscpFacadeErrorCode::ReplayIdentityConflict`] when the `messageUuid` is stored with other
    /// coordinates, and the open codes of a fresh wire.
    #[allow(clippy::too_many_arguments)]
    // Same reason as the builder: the open context mirrors the v1 entry argument for argument,
    // and the gate is a handle the caller must pass to reach the decrypt at all.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = openDmEnvelopeGated)
    )]
    pub fn open_gated(
        &self,
        wire: &str,
        viewer_user_uuid: &str,
        expected_sender_user_uuid: &str,
        expected_sender_device_uuid: Option<String>,
        allow_unsigned_legacy: bool,
        replay_identity_json: Option<String>,
        gate: &mut FscpReplayGate,
    ) -> Result<String, JsValue> {
        open_dm_gated(
            &self.material,
            gate,
            replay_identity_json.as_deref(),
            &InboundDm {
                wire,
                viewer_user_uuid,
                expected_sender_user_uuid,
                expected_sender_device_uuid: expected_sender_device_uuid.as_deref(),
                allow_unsigned_legacy,
            },
        )
        .map_err(js_error)
    }
}

/// `(senderDeviceUuid, messageUuid)` duplicate key of §5.3.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct MessageReplayKey {
    sender_device_uuid: String,
    message_uuid: String,
}

/// `(sessionId, dhPublic, n)` consumed-position key of §6.5.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct RatchetPosition {
    session_id: String,
    dh_public: [u8; 32],
    n: u32,
}

/// Both replay keys of one inbound wire.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReplayIdentity {
    message: MessageReplayKey,
    position: RatchetPosition,
}

/// Stored result of the first accepted wire.
#[derive(Clone, PartialEq, Eq)]
struct StoredVerdict {
    position: RatchetPosition,
    plaintext_json: String,
}

impl fmt::Debug for StoredVerdict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredVerdict")
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

/// Replay classification of one identity against the store.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReplayVerdict {
    Fresh,
    ExactStoredReplay { plaintext_json: String },
    DuplicateWithoutStoredResult,
}

impl ReplayVerdict {
    /// Frozen numeric vocabulary thrown across the boundary.
    const fn code(&self) -> u32 {
        match self {
            Self::Fresh => FSCP_REPLAY_VERDICT_FRESH,
            Self::ExactStoredReplay { .. } => FSCP_REPLAY_VERDICT_EXACT_STORED_REPLAY,
            Self::DuplicateWithoutStoredResult => {
                FSCP_REPLAY_VERDICT_DUPLICATE_WITHOUT_STORED_RESULT
            }
        }
    }

    /// Verdict name carried in the gate result JSON.
    const fn as_str(&self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::ExactStoredReplay { .. } => "exact_stored_replay",
            Self::DuplicateWithoutStoredResult => "duplicate_without_stored_result",
        }
    }
}

/// Names of the replay-identity JSON object; extra or missing fields fail closed.
const REPLAY_IDENTITY_FIELDS: [&str; 5] = [
    "senderDeviceUuid",
    "messageUuid",
    "sessionId",
    "dhPublicBase64Url",
    "ratchetN",
];

/// Longest accepted `sessionId`, in bytes.
const MAX_SESSION_ID_BYTES: usize = 128;

/// Parse the caller's replay identity.
///
/// The object is exactly the two duplicate keys of the spec: the uuids are canonicalised, the
/// ratchet public key must decode to 32 bytes of unpadded base64url and the session id must be a
/// non-empty token. Anything else is [`FscpFacadeErrorCode::InvalidReplayIdentity`].
fn parse_replay_identity(json: &str) -> Result<ReplayIdentity, FscpFacadeErrorCode> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| FscpFacadeErrorCode::InvalidReplayIdentity)?;
    let object = value
        .as_object()
        .ok_or(FscpFacadeErrorCode::InvalidReplayIdentity)?;
    if object.len() != REPLAY_IDENTITY_FIELDS.len()
        || !REPLAY_IDENTITY_FIELDS
            .iter()
            .all(|field| object.contains_key(*field))
    {
        return Err(FscpFacadeErrorCode::InvalidReplayIdentity);
    }

    let field = |name: &str| -> Result<&str, FscpFacadeErrorCode> {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .ok_or(FscpFacadeErrorCode::InvalidReplayIdentity)
    };
    let canonical_uuid = |name: &str| -> Result<String, FscpFacadeErrorCode> {
        Uuid::parse_str(field(name)?.trim())
            .map(|uuid| uuid.to_string())
            .map_err(|_| FscpFacadeErrorCode::InvalidReplayIdentity)
    };

    let session_id = field("sessionId")?.trim();
    if session_id.is_empty() || session_id.len() > MAX_SESSION_ID_BYTES {
        return Err(FscpFacadeErrorCode::InvalidReplayIdentity);
    }
    let dh_public = base64url::decode(field("dhPublicBase64Url")?.trim())
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .ok_or(FscpFacadeErrorCode::InvalidReplayIdentity)?;
    let n = object
        .get("ratchetN")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(FscpFacadeErrorCode::InvalidReplayIdentity)?;

    Ok(ReplayIdentity {
        message: MessageReplayKey {
            sender_device_uuid: canonical_uuid("senderDeviceUuid")?,
            message_uuid: canonical_uuid("messageUuid")?,
        },
        position: RatchetPosition {
            session_id: session_id.to_owned(),
            dh_public,
            n,
        },
    })
}

/// In-memory replay/freshness store of the FCS-2 inbound gate.
///
/// The store keeps the two §5.3/§6.5 duplicate keys and the result of the first accepted message.
/// Classification mirrors `fscp_client::v2::replay::classify_inbound_replay_v2` — a stored
/// `messageUuid` wins over a consumed position, a stored result with different coordinates is a
/// conflict, and a consumed position without a stored result is a silent drop (D37). The kernel
/// owner of that rule is the replay module above; `FCS2-5a` replaces this facade-local bookkeeping
/// with `FscpV2ReplayStore` + `gate_inbound_dm_v2` when the `fcs2` feature reaches this crate.
///
/// The store is in memory and process-local: a caller that needs durability persists the verdicts
/// itself (the kernel's port contract), which is part of the same `FCS2-5a` wiring.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[derive(Default)]
pub struct FscpReplayGate {
    stored: BTreeMap<MessageReplayKey, StoredVerdict>,
    positions: BTreeSet<RatchetPosition>,
    version: u32,
}

impl fmt::Debug for FscpReplayGate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FscpReplayGate")
            .field("stored", &self.stored.len())
            .field("positions", &self.positions.len())
            .field("version", &self.version)
            .finish()
    }
}

impl FscpReplayGate {
    /// An empty store: every wire is fresh until it is recorded.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Classify one identity without mutating the store.
    fn classify(&self, identity: &ReplayIdentity) -> Result<ReplayVerdict, FscpFacadeErrorCode> {
        if let Some(stored) = self.stored.get(&identity.message) {
            if stored.position != identity.position {
                return Err(FscpFacadeErrorCode::ReplayIdentityConflict);
            }
            return Ok(ReplayVerdict::ExactStoredReplay {
                plaintext_json: stored.plaintext_json.clone(),
            });
        }
        if self.positions.contains(&identity.position) {
            return Ok(ReplayVerdict::DuplicateWithoutStoredResult);
        }
        Ok(ReplayVerdict::Fresh)
    }

    /// Record an accepted message: its stored plaintext and its consumed position.
    fn record(&mut self, identity: &ReplayIdentity, plaintext_json: &str) {
        self.stored.insert(
            identity.message.clone(),
            StoredVerdict {
                position: identity.position.clone(),
                plaintext_json: plaintext_json.to_owned(),
            },
        );
        self.positions.insert(identity.position.clone());
        self.bump();
    }

    /// Consume a position without a stored result (kernel `put_ratchet_position`).
    fn record_position(&mut self, identity: &ReplayIdentity) {
        self.positions.insert(identity.position.clone());
        self.bump();
    }

    /// Parse and classify one replay identity, without crossing the JS boundary.
    fn classify_json(
        &self,
        replay_identity_json: &str,
    ) -> Result<ReplayVerdict, FscpFacadeErrorCode> {
        let identity = parse_replay_identity(replay_identity_json)?;
        self.classify(&identity)
    }

    /// Stored plaintext JSON of an exact replay, without crossing the JS boundary.
    fn stored_plaintext_json(
        &self,
        replay_identity_json: &str,
    ) -> Result<Option<String>, FscpFacadeErrorCode> {
        match self.classify_json(replay_identity_json)? {
            ReplayVerdict::ExactStoredReplay { plaintext_json } => Ok(Some(plaintext_json)),
            ReplayVerdict::Fresh | ReplayVerdict::DuplicateWithoutStoredResult => Ok(None),
        }
    }

    /// Advance the mutation counter read by [`Self::version`].
    fn bump(&mut self) {
        self.version = self.version.saturating_add(1);
    }
}

#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
impl FscpReplayGate {
    /// Classify one identity: `0` fresh, `1` exact stored replay, `2` position-only duplicate.
    ///
    /// A pure read: the store is not mutated, so a caller can ask before deciding to decrypt.
    ///
    /// # Errors
    ///
    /// Throws [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed object and
    /// [`FscpFacadeErrorCode::ReplayIdentityConflict`] when the `messageUuid` is stored with other
    /// ratchet coordinates.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = checkReplay)
    )]
    pub fn check_replay(&self, replay_identity_json: &str) -> Result<u32, JsValue> {
        self.classify_json(replay_identity_json)
            .map(|verdict| verdict.code())
            .map_err(js_error)
    }

    /// Stored plaintext JSON of an exact replay, or `null` when nothing is stored.
    ///
    /// # Errors
    ///
    /// Throws the same codes as [`Self::check_replay`]; a stored `messageUuid` with different
    /// coordinates is a conflict, never an empty result.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = storedPlaintext)
    )]
    pub fn stored_plaintext(&self, replay_identity_json: &str) -> Result<Option<String>, JsValue> {
        self.stored_plaintext_json(replay_identity_json)
            .map_err(js_error)
    }

    /// Mark `(sessionId, dhPublic, n)` consumed without storing a plaintext.
    ///
    /// # Errors
    ///
    /// Throws [`FscpFacadeErrorCode::InvalidReplayIdentity`] for a malformed object.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = recordRatchetPosition)
    )]
    pub fn record_ratchet_position(&mut self, replay_identity_json: &str) -> Result<(), JsValue> {
        let identity = parse_replay_identity(replay_identity_json).map_err(js_error)?;
        self.record_position(&identity);
        Ok(())
    }

    /// Mutation counter: bumped by every recorded verdict and never by a duplicate read.
    #[cfg_attr(
        feature = "bindings",
        wasm_bindgen::prelude::wasm_bindgen(js_name = version)
    )]
    pub fn version(&self) -> u32 {
        self.version
    }
}

/// Build the gate result JSON.
fn gate_result_json(
    verdict: &ReplayVerdict,
    plaintext_json: Option<&str>,
) -> Result<String, FscpFacadeErrorCode> {
    let plaintext = match plaintext_json {
        Some(raw) => serde_json::from_str::<serde_json::Value>(raw)
            .map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)?,
        None => serde_json::Value::Null,
    };
    Ok(serde_json::json!({
        "verdict": verdict.as_str(),
        "verdictCode": verdict.code(),
        "plaintext": plaintext,
    })
    .to_string())
}

/// Gate one inbound DM before any decrypt.
fn open_dm_gated(
    material: &FscpLocalMaterial,
    gate: &mut FscpReplayGate,
    replay_identity_json: Option<&str>,
    inbound: &InboundDm<'_>,
) -> Result<String, FscpFacadeErrorCode> {
    let replay_identity_json =
        replay_identity_json.ok_or(FscpFacadeErrorCode::ReplayStoreRequired)?;
    let identity = parse_replay_identity(replay_identity_json)?;
    let verdict = gate.classify(&identity)?;

    let plaintext_json = match &verdict {
        ReplayVerdict::Fresh => {
            let plaintext = open_dm(material, inbound)?;
            gate.record(&identity, &plaintext);
            Some(plaintext)
        }
        ReplayVerdict::ExactStoredReplay { plaintext_json } => Some(plaintext_json.clone()),
        ReplayVerdict::DuplicateWithoutStoredResult => None,
    };
    gate_result_json(&verdict, plaintext_json.as_deref())
}

/// ABI version of the FSCP JS facade.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_abi_version() -> u32 {
    FSCP_FACADE_ABI_VERSION
}

/// Import the opaque serialized session state into an in-memory handle.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidSessionState`] if the blob is not a decodable profile
/// record (bad JSON, non-canonical base64url, unexpected key length, partial device keys).
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_import_session_state(serialized: &str) -> Result<FscpSessionState, JsValue> {
    FscpSessionState::parse(serialized).map_err(js_error)
}

/// Open one DM envelope from a serialized session state (one-shot variant of
/// [`FscpSessionState::open`]).
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidSessionState`] for a bad state and the decryption/sender
/// code of the failing step, as a JS number.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_open_dm_envelope(
    wire: &str,
    session_state: &str,
    viewer_user_uuid: &str,
    expected_sender_user_uuid: &str,
    expected_sender_device_uuid: Option<String>,
    allow_unsigned_legacy: bool,
) -> Result<String, JsValue> {
    let state = FscpSessionState::parse(session_state).map_err(js_error)?;
    open_dm(
        &state.material,
        &InboundDm {
            wire,
            viewer_user_uuid,
            expected_sender_user_uuid,
            expected_sender_device_uuid: expected_sender_device_uuid.as_deref(),
            allow_unsigned_legacy,
        },
    )
    .map_err(js_error)
}

/// Safety number v1 (lowercase hex SHA-256) of two epoch identity public keys.
///
/// Identity keys are unpadded base64url; participant order does not matter (the preimage sorts
/// them). The value is frozen by `documents/test-vectors/fingerprint-v1.json`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidSafetyNumberInput`] when a key is not 32 bytes of
/// unpadded base64url.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_safety_number(
    key_epoch_id: &str,
    conversation_uuid: &str,
    identity_public_key_a: &str,
    identity_public_key_b: &str,
) -> Result<String, JsValue> {
    safety_number_hex(
        key_epoch_id,
        conversation_uuid,
        identity_public_key_a,
        identity_public_key_b,
    )
    .map_err(js_error)
}

/// Safety number v2 (lowercase hex SHA-512, 128 characters) of both identity/epoch pairs.
///
/// Each participant contributes `(userUuid, keyEpochId, Ed25519 public key, ML-DSA-65 public key)`.
/// `keyEpochId` is the epoch identity used in this 1:1 session, so the two sides may differ and
/// still compute the same number; the participant order does not matter (the kernel orders the
/// identities by public key). Available only with the `fcs2` feature; the value is frozen by
/// `tools/fscp_harness/goldens/safety_number_v2.json`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidSafetyNumberV2Input`] when an id is not a UUID, a key is
/// not unpadded base64url, an Ed25519 key is not 32 bytes, an ML-DSA-65 key is not 1952 bytes, or
/// both identities carry the same signing keys.
#[cfg(feature = "fcs2")]
#[allow(clippy::too_many_arguments)]
// Same reason as the builder: the two identity pairs are the wire of this entry, and the TS
// wrapper forwards the caller's strings unchanged.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_safety_number_v2(
    conversation_uuid: &str,
    user_uuid_a: &str,
    key_epoch_id_a: &str,
    ed25519_public_key_a: &str,
    ml_dsa65_public_key_a: &str,
    user_uuid_b: &str,
    key_epoch_id_b: &str,
    ed25519_public_key_b: &str,
    ml_dsa65_public_key_b: &str,
) -> Result<String, JsValue> {
    safety_number_v2_value(
        conversation_uuid,
        user_uuid_a,
        key_epoch_id_a,
        ed25519_public_key_a,
        ml_dsa65_public_key_a,
        user_uuid_b,
        key_epoch_id_b,
        ed25519_public_key_b,
        ml_dsa65_public_key_b,
    )
    .map(|value| value.as_str().to_owned())
    .map_err(js_error)
}

/// Fresh replay/freshness store for [`FscpSessionState::open_gated`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_replay_gate_new() -> FscpReplayGate {
    FscpReplayGate::new()
}

// ── Transport-free profile surface (ABI 3) ───────────────────────────────────
//
// Every entry below is pure with respect to the transport: it reads the sealed profile through the
// `KeyStorage` port, builds or opens bytes with the kernel and returns JSON. No entry of this block
// returns a private key, and none opens a key from JavaScript.

/// Sealed-profile store the transport-free entries read and write.
///
/// [`WebFscpKeyStorage`] is the browser implementation (IndexedDB plus a non-extractable DEK); the
/// host tests inject an in-memory double, so the entry logic — owner normalisation, fail-closed
/// ordering and the JSON it returns — runs without a browser.
trait FacadeStore: KeyStorage {
    /// Map one store failure onto the frozen facade code.
    fn error_code(error: &Self::Error) -> FscpFacadeErrorCode;
}

impl FacadeStore for WebFscpKeyStorage {
    fn error_code(error: &WebFscpStorageError) -> FscpFacadeErrorCode {
        storage_code(error)
    }
}

/// Map one backup-kernel failure onto the frozen facade code.
fn backup_code(error: &FscpBackupError) -> FscpFacadeErrorCode {
    match error.kind() {
        FscpBackupErrorKind::AeadAuthFailed => FscpFacadeErrorCode::BackupAuthFailed,
        FscpBackupErrorKind::KdfFailed => FscpFacadeErrorCode::BackupKdfFailed,
        // `FscpBackupErrorKind` is non-exhaustive: a future structural rejection keeps the
        // structural code instead of inventing one here.
        _ => FscpFacadeErrorCode::BackupMalformed,
    }
}

/// Map a group-build rejection onto the frozen facade code.
fn group_build_code(error: &GroupEnvelopeBuildError) -> FscpFacadeErrorCode {
    match error {
        GroupEnvelopeBuildError::SigningKeyTooShort => FscpFacadeErrorCode::SigningKeyUnavailable,
        GroupEnvelopeBuildError::TooManyMembers { .. } => FscpFacadeErrorCode::InvalidBuildInput,
        _ => FscpFacadeErrorCode::EnvelopeBuildFailed,
    }
}

/// Map an organizer-build rejection onto the frozen facade code.
fn organizer_build_code(error: &OrganizerEnvelopeBuildError) -> FscpFacadeErrorCode {
    match error {
        OrganizerEnvelopeBuildError::SigningKeyTooShort => {
            FscpFacadeErrorCode::SigningKeyUnavailable
        }
        OrganizerEnvelopeBuildError::RevisionMustBePositive
        | OrganizerEnvelopeBuildError::TooManyEntities { .. }
        | OrganizerEnvelopeBuildError::State(_) => FscpFacadeErrorCode::InvalidBuildInput,
        _ => FscpFacadeErrorCode::EnvelopeBuildFailed,
    }
}

/// Parse one params object; any other JSON is [`FscpFacadeErrorCode::InvalidParams`].
fn params_object(raw: &str) -> Result<Map<String, Value>, FscpFacadeErrorCode> {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(FscpFacadeErrorCode::InvalidParams),
    }
}

/// Reject a params key this entry does not read, so a typo cannot silently take a default.
fn reject_unknown_fields(
    map: &Map<String, Value>,
    allowed: &[&str],
) -> Result<(), FscpFacadeErrorCode> {
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(FscpFacadeErrorCode::InvalidParams);
    }
    Ok(())
}

fn required_str<'a>(
    map: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, FscpFacadeErrorCode> {
    map.get(key)
        .and_then(Value::as_str)
        .ok_or(FscpFacadeErrorCode::InvalidParams)
}

fn optional_str<'a>(
    map: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a str>, FscpFacadeErrorCode> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(FscpFacadeErrorCode::InvalidParams),
    }
}

fn required_u64(map: &Map<String, Value>, key: &str) -> Result<u64, FscpFacadeErrorCode> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or(FscpFacadeErrorCode::InvalidParams)
}

fn optional_u64(map: &Map<String, Value>, key: &str) -> Result<Option<u64>, FscpFacadeErrorCode> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or(FscpFacadeErrorCode::InvalidParams),
    }
}

fn required_i64(map: &Map<String, Value>, key: &str) -> Result<i64, FscpFacadeErrorCode> {
    map.get(key)
        .and_then(Value::as_i64)
        .ok_or(FscpFacadeErrorCode::InvalidParams)
}

fn optional_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, FscpFacadeErrorCode> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(FscpFacadeErrorCode::InvalidParams),
    }
}

/// `(ownerUserUuid, profileId)` — the account and the origin namespace every store entry carries.
struct StoreParams<'a> {
    owner_user_uuid: &'a str,
    profile_id: &'a str,
}

fn parse_store_params<'a>(
    map: &'a Map<String, Value>,
) -> Result<StoreParams<'a>, FscpFacadeErrorCode> {
    Ok(StoreParams {
        owner_user_uuid: required_str(map, "ownerUserUuid")?,
        profile_id: required_str(map, "profileId")?,
    })
}

/// The owner id the store and the envelope AAD are keyed by.
fn owner_norm(owner_user_uuid: &str) -> Result<String, FscpFacadeErrorCode> {
    let normalized = normalize_owner(owner_user_uuid);
    if normalized.is_empty() {
        return Err(FscpFacadeErrorCode::InvalidOwner);
    }
    Ok(normalized)
}

/// Open the sealed-profile store of one origin namespace.
async fn open_store(profile_id: &str) -> Result<WebFscpKeyStorage, FscpFacadeErrorCode> {
    WebFscpKeyStorage::open(profile_id)
        .await
        .map_err(|error| storage_code(&error))
}

/// Read the stored profile material, `None` when this namespace never stored one.
async fn load_optional_material<S>(
    storage: &S,
    owner_norm: &str,
) -> Result<Option<FscpLocalMaterial>, FscpFacadeErrorCode>
where
    S: FacadeStore,
{
    match load_fscp_local_material(storage, owner_norm).await {
        Ok(material) => Ok(material),
        Err(FscpKeyMaterialError::Storage(error)) => Err(S::error_code(&error)),
        Err(FscpKeyMaterialError::EmptyOwner) => Err(FscpFacadeErrorCode::InvalidOwner),
        // The record authenticated but is not decodable local material.
        Err(_) => Err(FscpFacadeErrorCode::InvalidSessionState),
    }
}

/// Read the stored profile material or fail closed with [`FscpFacadeErrorCode::ProfileNotStored`].
async fn load_material<S>(
    storage: &S,
    owner_norm: &str,
) -> Result<FscpLocalMaterial, FscpFacadeErrorCode>
where
    S: FacadeStore,
{
    load_optional_material(storage, owner_norm)
        .await?
        .ok_or(FscpFacadeErrorCode::ProfileNotStored)
}

/// Public projection of one stored profile: ids and public halves only.
fn profile_summary_value(
    owner_norm: &str,
    material: &FscpLocalMaterial,
) -> Result<Value, FscpFacadeErrorCode> {
    let signing = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key())
        .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
    let device_signing = device_signing_public_key_base64_url(material)
        .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
    Ok(serde_json::json!({
        "ownerUserUuid": owner_norm,
        "deviceKeyId": material.device_uuid_from_server(),
        "keyEpochId": BOOTSTRAP_KEY_EPOCH_ID,
        "agreementPublicKeyBase64Url": agreement_public_key_base64_url(material),
        "deviceAgreementPublicKeyBase64Url": device_agreement_public_key_base64_url(material),
        "signingPublicKeyBase64Url": base64url::encode(signing.public_key().as_bytes()),
        "deviceSigningPublicKeyBase64Url": device_signing,
        "hasDeviceHalves": material.device_keys().is_some(),
    }))
}

/// Summary JSON of one material; the transport-free entries return exactly this object.
fn profile_summary_json(
    owner_norm: &str,
    material: &FscpLocalMaterial,
) -> Result<String, FscpFacadeErrorCode> {
    profile_summary_value(owner_norm, material).map(|value| value.to_string())
}

/// Summary JSON of the stored profile, `None` when nothing is stored.
async fn profile_summary<S>(
    storage: &S,
    owner_user_uuid: &str,
) -> Result<Option<String>, FscpFacadeErrorCode>
where
    S: FacadeStore,
{
    let owner_norm = owner_norm(owner_user_uuid)?;
    let Some(material) = load_optional_material(storage, &owner_norm).await? else {
        return Ok(None);
    };
    profile_summary_json(&owner_norm, &material).map(Some)
}

/// Validate one serialized profile record, seal it through `sealer` and return the revision.
async fn persist_profile_json<S>(
    record_json: &str,
    owner_user_uuid: &str,
    sealer: &mut S,
) -> Result<String, FscpFacadeErrorCode>
where
    S: FscpStateSealer,
{
    // `FscpSessionState::parse` is the validation the write depends on: the blob must decode into
    // a profile record and derive usable material before anything is sealed or stored.
    let state = FscpSessionState::parse(record_json)?;
    let (sealed_json, revision) = persist_sealed_record(&state, owner_user_uuid, sealer).await?;
    // The sealed envelope is the store's copy; the caller receives the revision only.
    drop(sealed_json);
    Ok(serde_json::json!({ "revision": revision }).to_string())
}

/// Clear the stored profile of `owner_user_uuid`; an empty owner is a silent no-op.
///
/// The check-and-remove window runs under the per-owner gate: a persist or restore in another tab
/// must not interleave with the wipe. The adapter's `KeyStorage::clear_profile` stays gate-free so
/// callers that already hold the serializer do not re-enter it.
async fn clear_profile<S>(storage: &mut S, owner_user_uuid: &str) -> Result<(), FscpFacadeErrorCode>
where
    S: FacadeStore,
{
    let executor = WebLocksExecutor;
    executor
        .run(owner_user_uuid, || async {
            match clear_fscp_material_for_user(storage, owner_user_uuid).await {
                Ok(()) => Ok(()),
                Err(FscpKeyMaterialError::Storage(error)) => Err(S::error_code(&error)),
                Err(_) => Err(FscpFacadeErrorCode::InvalidOwner),
            }
        })
        .await
}

/// KDF override object of a backup payload (`{ memoryKiB?, iterations? }`).
///
/// Production floor for a password backup: an explicit `memoryKiB` below
/// [`KEY_BACKUP_KDF_MIN_MEMORY_KIB`] or `iterations` below [`KEY_BACKUP_KDF_MIN_ITERATIONS`] is
/// refused, so a JS caller cannot seal a new backup weaker than the defaults. Absent fields keep
/// the defaults and [`KEY_BACKUP_KDF_MAX_MEMORY_KIB`] / [`KEY_BACKUP_KDF_MAX_ITERATIONS`] bound
/// the work.
fn parse_kdf(map: &Map<String, Value>) -> Result<Option<KdfOverrides>, FscpFacadeErrorCode> {
    parse_kdf_with_min_iterations(map, KEY_BACKUP_KDF_MIN_ITERATIONS)
}

/// [`parse_kdf`] with the minimum pass count of the backup kind being sealed.
fn parse_kdf_with_min_iterations(
    map: &Map<String, Value>,
    min_iterations: u64,
) -> Result<Option<KdfOverrides>, FscpFacadeErrorCode> {
    match map.get("kdf") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(kdf)) => {
            reject_unknown_fields(kdf, &["memoryKiB", "iterations"])?;
            let memory_kib = optional_u64(kdf, "memoryKiB")?;
            let iterations = optional_u64(kdf, "iterations")?;
            if memory_kib.is_some_and(|value| {
                !(KEY_BACKUP_KDF_MIN_MEMORY_KIB..=KEY_BACKUP_KDF_MAX_MEMORY_KIB).contains(&value)
            }) || iterations.is_some_and(|value| {
                !(min_iterations..=KEY_BACKUP_KDF_MAX_ITERATIONS).contains(&value)
            }) {
                return Err(FscpFacadeErrorCode::InvalidParams);
            }
            Ok(Some(KdfOverrides {
                memory_kib,
                iterations,
            }))
        }
        Some(_) => Err(FscpFacadeErrorCode::InvalidParams),
    }
}

/// Inputs of the sealed password backup.
struct KeyBackupParams<'a> {
    password: &'a str,
    backup_revision: u64,
    epoch_set_revision: u64,
    backup_key_id: &'a str,
    kdf: Option<KdfOverrides>,
}

fn parse_key_backup_params<'a>(
    map: &'a Map<String, Value>,
) -> Result<KeyBackupParams<'a>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "password",
            "backupRevision",
            "epochSetRevision",
            "backupKeyId",
            "kdf",
        ],
    )?;
    Ok(KeyBackupParams {
        password: required_str(map, "password")?,
        backup_revision: required_u64(map, "backupRevision")?,
        epoch_set_revision: required_u64(map, "epochSetRevision")?,
        backup_key_id: required_str(map, "backupKeyId")?,
        kdf: parse_kdf(map)?,
    })
}

/// Seal the bootstrap plaintext of the stored profile under `password`.
fn sealed_key_backup_json<R>(
    owner_norm: &str,
    params: &KeyBackupParams<'_>,
    material: &FscpLocalMaterial,
    rng: &mut R,
) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    let plaintext = bootstrap_plaintext_from_local_material(material);
    let payload = create_key_backup(
        rng,
        &CreateKeyBackupParams {
            user_uuid: owner_norm,
            password: params.password,
            plaintext: &plaintext,
            backup_revision: params.backup_revision,
            epoch_set_revision: params.epoch_set_revision,
            backup_key_id: params.backup_key_id,
            kdf: params.kdf,
        },
    )
    .map_err(|_| FscpFacadeErrorCode::BackupBuildFailed)?;
    serde_json::to_string(&payload).map_err(|_| FscpFacadeErrorCode::SessionStateSerialization)
}

/// Inputs of the sealed recovery backup.
struct RecoveryBackupParams<'a> {
    recovery_phrase: &'a str,
    recovery_revision: u64,
    epoch_set_revision: u64,
    recovery_key_id: &'a str,
    wordlist_id: Option<&'a str>,
    words_count: Option<u64>,
    kdf: Option<KdfOverrides>,
}

fn parse_recovery_backup_params<'a>(
    map: &'a Map<String, Value>,
) -> Result<RecoveryBackupParams<'a>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "recoveryPhrase",
            "recoveryRevision",
            "epochSetRevision",
            "recoveryKeyId",
            "wordlistId",
            "wordsCount",
            "kdf",
        ],
    )?;
    Ok(RecoveryBackupParams {
        recovery_phrase: required_str(map, "recoveryPhrase")?,
        recovery_revision: required_u64(map, "recoveryRevision")?,
        epoch_set_revision: required_u64(map, "epochSetRevision")?,
        recovery_key_id: required_str(map, "recoveryKeyId")?,
        wordlist_id: optional_str(map, "wordlistId")?,
        words_count: optional_u64(map, "wordsCount")?,
        kdf: parse_kdf_with_min_iterations(map, KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS)?,
    })
}

/// Seal the bootstrap plaintext of the stored profile under `recovery_phrase`.
fn sealed_recovery_backup_json<R>(
    owner_norm: &str,
    params: &RecoveryBackupParams<'_>,
    material: &FscpLocalMaterial,
    rng: &mut R,
) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    let plaintext = bootstrap_plaintext_from_local_material(material);
    let payload = create_recovery_backup(
        rng,
        &CreateRecoveryBackupParams {
            user_uuid: owner_norm,
            recovery_phrase: params.recovery_phrase,
            plaintext: &plaintext,
            recovery_revision: params.recovery_revision,
            epoch_set_revision: params.epoch_set_revision,
            recovery_key_id: params.recovery_key_id,
            wordlist_id: params.wordlist_id,
            words_count: params.words_count,
            kdf: params.kdf,
        },
    )
    .map_err(|_| FscpFacadeErrorCode::BackupBuildFailed)?;
    serde_json::to_string(&payload).map_err(|_| FscpFacadeErrorCode::SessionStateSerialization)
}

/// Decode and authenticate one password backup; nothing is written here.
///
/// The plaintext is the user's own key material, so it stays in Rust: the restore entries hand it
/// straight to the record writer and never return it.
fn decrypt_key_backup_payload(
    payload_json: &str,
    password: &str,
    expected_owner_norm: &str,
) -> Result<KeyBackupPlaintext, FscpFacadeErrorCode> {
    let value: Value = serde_json::from_str(payload_json)
        .map_err(|_| FscpFacadeErrorCode::InvalidBackupPayload)?;
    let payload =
        parse_key_backup_payload(&value).map_err(|_| FscpFacadeErrorCode::InvalidBackupPayload)?;
    // `userUuid` is part of the AEAD AAD, so a payload that authenticates names its account; the
    // comparison runs first and fails closed: a payload naming another account is refused before
    // the KDF, while a body tampered under the same owner still fails authentication (25).
    if normalize_owner(&payload.user_uuid) != expected_owner_norm {
        return Err(FscpFacadeErrorCode::BackupOwnerMismatch);
    }
    decrypt_key_backup(&payload, password).map_err(|error| backup_code(&error))
}

/// Decode and authenticate one recovery backup; nothing is written here.
fn decrypt_recovery_backup_payload(
    payload_json: &str,
    recovery_phrase: &str,
    expected_owner_norm: &str,
) -> Result<KeyBackupPlaintext, FscpFacadeErrorCode> {
    let payload: RecoveryBackupPayload = serde_json::from_str(payload_json)
        .map_err(|_| FscpFacadeErrorCode::InvalidBackupPayload)?;
    if normalize_owner(&payload.user_uuid) != expected_owner_norm {
        return Err(FscpFacadeErrorCode::BackupOwnerMismatch);
    }
    decrypt_recovery_backup(&payload, recovery_phrase).map_err(|error| backup_code(&error))
}

/// Restore one authenticated backup plaintext into the sealed store.
///
/// The pipeline is decrypt → restore → persist: the caller has already authenticated the payload,
/// the material is rebuilt inside Rust, and the sealed writer is the last step, so a failed restore
/// never reaches the store. The record is encoded with the same
/// `profile_record_from_local_material` that `persist_fscp_local_material` writes, and the sealed
/// writer is the same one that call reaches (`KeyStorage::set_profile` → `seal_profile_record`),
/// which is why the revision is available to return.
async fn restore_into_store<S>(
    owner_user_uuid: &str,
    plaintext: &KeyBackupPlaintext,
    sealer: &mut S,
) -> Result<String, FscpFacadeErrorCode>
where
    S: FscpStateSealer,
{
    let owner_norm = owner_norm(owner_user_uuid)?;
    let material = restore_local_material_from_backup_plaintext(plaintext)
        .map_err(|_| FscpFacadeErrorCode::BackupMalformed)?;
    let record = profile_record_from_local_material(&material);
    let envelope = sealer.seal_profile(&owner_norm, &record).await?;
    let mut summary = profile_summary_value(&owner_norm, &material)?;
    if let Value::Object(fields) = &mut summary {
        fields.insert("revision".to_owned(), Value::from(envelope.revision));
    }
    Ok(summary.to_string())
}

/// Public projection of the bootstrap key-backup plaintext of one material.
///
/// The two private halves of the plaintext stay in Rust: the sealed backup entries
/// ([`fscp_create_key_backup`], [`fscp_create_recovery_backup`]) build the plaintext themselves, so
/// no caller needs the secret fields to produce a backup.
fn bootstrap_summary_json(material: &FscpLocalMaterial) -> Result<String, FscpFacadeErrorCode> {
    let plaintext = bootstrap_plaintext_from_local_material(material);
    let key_epochs: Vec<Value> = plaintext
        .key_epochs
        .iter()
        .map(|epoch| {
            serde_json::json!({
                "keyEpochId": epoch.key_epoch_id,
                "status": epoch.status,
                "epochAccountIdentityPublicKeyBase64Url":
                    epoch.epoch_account_identity_public_key_base64_url,
                "conversationKeyBackupCount": epoch.conversation_key_backups.len(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "primaryKeyEpochId": plaintext.primary_key_epoch_id,
        "keyEpochs": key_epochs,
    })
    .to_string())
}

/// Generate one recovery phrase from `rng`.
fn recovery_phrase_from_rng<R>(rng: &mut R) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    generate_recovery_phrase(rng).map_err(|_| FscpFacadeErrorCode::RandomUnavailable)
}

/// Preview text of one serialized message plaintext.
fn plaintext_preview_json(plaintext_json: &str) -> Result<String, FscpFacadeErrorCode> {
    let value: Value = serde_json::from_str(plaintext_json)
        .map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)?;
    let plaintext = normalize_fscp_message_plaintext(&value)
        .map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)?;
    Ok(plaintext_to_preview(&plaintext))
}

/// `conversationUuid` of a 1:1 conversation.
///
/// The derivation is the kernel's: this delegates to `fscp_client::dm_conversation_uuid`, the
/// `fscp_core` function `fscp_client::envelope` calls, so no second formula exists here.
fn dm_conversation_uuid_value(
    owner_user_uuid: &str,
    peer_user_uuid: &str,
) -> Result<String, FscpFacadeErrorCode> {
    let owner = parse_wire_uuid(owner_user_uuid)?;
    let peer = parse_wire_uuid(peer_user_uuid)?;
    Ok(dm_conversation_uuid(&owner, &peer).to_string())
}

/// Inputs of the key-free DM builder.
struct DmBuildParams<'a> {
    sender_user_uuid: &'a str,
    receiver_user_uuid: &'a str,
    receiver_agreement_public_key_base64_url: &'a str,
    message_body: Option<&'a str>,
    message_payload: Option<Value>,
    message_uuid: &'a str,
    message_key_id: &'a str,
    created_at: &'a str,
}

fn parse_dm_build_params(
    map: &Map<String, Value>,
) -> Result<DmBuildParams<'_>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "senderUserUuid",
            "receiverUserUuid",
            "receiverAgreementPublicKeyBase64Url",
            "messageBody",
            "messagePayload",
            "messageUuid",
            "messageKeyId",
            "createdAt",
        ],
    )?;
    let message_body = optional_str(map, "messageBody")?;
    let message_payload = parse_message_payload(map)?;
    if message_body.is_some() == message_payload.is_some() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    Ok(DmBuildParams {
        sender_user_uuid: required_str(map, "senderUserUuid")?,
        receiver_user_uuid: required_str(map, "receiverUserUuid")?,
        receiver_agreement_public_key_base64_url: required_str(
            map,
            "receiverAgreementPublicKeyBase64Url",
        )?,
        message_body,
        message_payload,
        message_uuid: required_str(map, "messageUuid")?,
        message_key_id: required_str(map, "messageKeyId")?,
        created_at: required_str(map, "createdAt")?,
    })
}

/// Read the optional `messagePayload` object; a non-object is a build input error.
fn parse_message_payload(map: &Map<String, Value>) -> Result<Option<Value>, FscpFacadeErrorCode> {
    match map.get("messagePayload") {
        None | Some(Value::Null) => Ok(None),
        Some(value @ Value::Object(_)) => Ok(Some(value.clone())),
        Some(_) => Err(FscpFacadeErrorCode::InvalidEnvelopeInput),
    }
}

/// Inputs of the unpinned DM read.
struct DmOpenParams<'a> {
    wire: &'a str,
    viewer_user_uuid: &'a str,
    allow_unsigned_legacy: bool,
}

fn parse_dm_open_params(map: &Map<String, Value>) -> Result<DmOpenParams<'_>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "wire",
            "viewerUserUuid",
            "allowUnsignedLegacy",
        ],
    )?;
    Ok(DmOpenParams {
        wire: required_str(map, "wire")?,
        viewer_user_uuid: required_str(map, "viewerUserUuid")?,
        allow_unsigned_legacy: optional_bool(map, "allowUnsignedLegacy")?.unwrap_or(false),
    })
}

/// Open one DM wire without a sender pin and return the plaintext and the parsed envelope.
fn open_dm_unpinned_json(
    material: &FscpLocalMaterial,
    params: &DmOpenParams<'_>,
) -> Result<String, FscpFacadeErrorCode> {
    let opened = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: params.wire,
        viewer_user_uuid: params.viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
        allow_unsigned_legacy: params.allow_unsigned_legacy,
    })
    .map_err(|error| decrypt_code(error.category()))?;
    let plaintext_json = serde_json::to_string(&opened.plaintext)
        .map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)?;
    let envelope_json = serde_json::to_string(&opened.envelope)
        .map_err(|_| FscpFacadeErrorCode::MalformedEnvelope)?;
    Ok(serde_json::json!({
        "plaintextJson": plaintext_json,
        "envelopeJson": envelope_json,
    })
    .to_string())
}

/// Wire inputs of the group builder; the store is opened by the export, not by the build.
struct GroupWireParams<'a> {
    conversation_uuid: &'a str,
    sender_user_uuid: &'a str,
    recipients: Vec<FscpGroupRecipientInput>,
    message_body: Option<&'a str>,
    message_payload: Option<Value>,
    message_uuid: &'a str,
    message_key_id: &'a str,
    created_at: &'a str,
}

fn parse_group_wire_params(
    map: &Map<String, Value>,
) -> Result<GroupWireParams<'_>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "conversationUuid",
            "senderUserUuid",
            "recipients",
            "messageBody",
            "messagePayload",
            "messageUuid",
            "messageKeyId",
            "createdAt",
        ],
    )?;
    let message_body = optional_str(map, "messageBody")?;
    let message_payload = parse_message_payload(map)?;
    if message_body.is_some() == message_payload.is_some() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    let Some(Value::Array(rows)) = map.get("recipients") else {
        return Err(FscpFacadeErrorCode::InvalidParams);
    };
    let mut recipients = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_object().ok_or(FscpFacadeErrorCode::InvalidParams)?;
        reject_unknown_fields(row, &["userUuid", "agreementPublicKeyBase64Url"])?;
        recipients.push(FscpGroupRecipientInput {
            user_uuid: parse_wire_uuid(required_str(row, "userUuid")?)?,
            agreement_public_key: decode_agreement_public_key_bytes(required_str(
                row,
                "agreementPublicKeyBase64Url",
            )?)
            .map_err(|_| FscpFacadeErrorCode::InvalidEnvelopeInput)?,
        });
    }
    Ok(GroupWireParams {
        conversation_uuid: required_str(map, "conversationUuid")?,
        sender_user_uuid: required_str(map, "senderUserUuid")?,
        recipients,
        message_body,
        message_payload,
        message_uuid: required_str(map, "messageUuid")?,
        message_key_id: required_str(map, "messageKeyId")?,
        created_at: required_str(map, "createdAt")?,
    })
}

/// Build one group wire with the member material of the caller's profile.
fn build_group_wire<R>(
    rng: &mut R,
    owner_norm: &str,
    material: &FscpLocalMaterial,
    params: &GroupWireParams<'_>,
) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    if params.created_at.trim().is_empty() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    // The stored material signs as its owner: a caller must not attribute the wire to another
    // member, because the v1 group read verifies the embedded sender key, not the account binding.
    if parse_wire_uuid(params.sender_user_uuid)? != parse_wire_uuid(owner_norm)? {
        return Err(FscpFacadeErrorCode::InvalidBuildInput);
    }
    build_fscp_group_wire_envelope(
        rng,
        &FscpWireClock {
            message_uuid: parse_wire_uuid(params.message_uuid)?,
            message_key_id: parse_wire_uuid(params.message_key_id)?,
            created_at: params.created_at.trim().to_owned(),
        },
        &BuildFscpGroupWireEnvelopeParams {
            conversation_uuid: parse_wire_uuid(params.conversation_uuid)?,
            sender_user_uuid: parse_wire_uuid(params.sender_user_uuid)?,
            sender_agreement_private_key: *material.agreement_private_key(),
            sender_signing_private_key: material.signing_private_key().to_vec(),
            recipients: params.recipients.clone(),
            message_body: params.message_body.map(str::to_owned),
            message_payload: params.message_payload.clone(),
        },
    )
    .map_err(|error| group_build_code(&error))
}

/// Open one group wire addressed to the viewer.
fn open_group_wire_json(
    material: &FscpLocalMaterial,
    wire: &str,
    viewer_user_uuid: &str,
) -> Result<String, FscpFacadeErrorCode> {
    let opened = decrypt_fscp_group_wire_envelope(&DecryptFscpGroupWireEnvelopeParams {
        wire,
        viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
    })
    .map_err(|error| decrypt_code(error.category()))?;
    Ok(serde_json::json!({
        "plaintext": opened.plaintext,
        "conversationUuid": opened.conversation_uuid,
        "messageUuid": opened.message_uuid,
        "senderUserUuid": opened.sender_user_uuid,
        "createdAt": opened.created_at,
    })
    .to_string())
}

/// Wire inputs of the organizer builder.
struct OrganizerWireParams<'a> {
    revision: u64,
    state: Value,
    updated_at: &'a str,
    now_ms: i64,
}

fn parse_organizer_wire_params(
    map: &Map<String, Value>,
) -> Result<OrganizerWireParams<'_>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "revision",
            "state",
            "updatedAt",
            "nowMs",
        ],
    )?;
    let Some(state @ Value::Object(_)) = map.get("state") else {
        return Err(FscpFacadeErrorCode::InvalidParams);
    };
    Ok(OrganizerWireParams {
        revision: required_u64(map, "revision")?,
        state: state.clone(),
        updated_at: required_str(map, "updatedAt")?,
        now_ms: required_i64(map, "nowMs")?,
    })
}

/// Build one organizer wire over the owner's stored material.
fn build_organizer_wire<R>(
    rng: &mut R,
    owner_norm: &str,
    material: &FscpLocalMaterial,
    params: &OrganizerWireParams<'_>,
) -> Result<String, FscpFacadeErrorCode>
where
    R: SecureRandom + ?Sized,
{
    if params.updated_at.trim().is_empty() {
        return Err(FscpFacadeErrorCode::InvalidEnvelopeInput);
    }
    build_fscp_organizer_wire_envelope(
        rng,
        &BuildFscpOrganizerWireEnvelopeParams {
            owner_user_uuid: parse_wire_uuid(owner_norm)?,
            owner_agreement_private_key: *material.agreement_private_key(),
            owner_signing_private_key: material.signing_private_key(),
            revision: params.revision,
            state: &params.state,
            updated_at: params.updated_at.trim(),
            now_ms: params.now_ms,
        },
    )
    .map_err(|error| organizer_build_code(&error))
}

/// Inputs of the organizer read.
struct OrganizerOpenParams<'a> {
    wire: &'a str,
    created_at_ms: i64,
    client_updated_at: &'a str,
}

fn parse_organizer_open_params(
    map: &Map<String, Value>,
) -> Result<OrganizerOpenParams<'_>, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "wire",
            "createdAtMs",
            "clientUpdatedAt",
        ],
    )?;
    Ok(OrganizerOpenParams {
        wire: required_str(map, "wire")?,
        created_at_ms: required_i64(map, "createdAtMs")?,
        client_updated_at: required_str(map, "clientUpdatedAt")?,
    })
}

/// Open one organizer wire owned by the caller.
fn open_organizer_wire_json(
    owner_norm: &str,
    material: &FscpLocalMaterial,
    params: &OrganizerOpenParams<'_>,
) -> Result<String, FscpFacadeErrorCode> {
    let opened = decrypt_fscp_organizer_wire_envelope(&DecryptFscpOrganizerWireEnvelopeParams {
        wire: params.wire,
        owner_user_uuid: owner_norm,
        agreement_private_key: material.agreement_private_key(),
        normalize_fallback: FscpOrganizerNormalizeFallback {
            created_at_ms: params.created_at_ms,
            client_updated_at: params.client_updated_at,
        },
    })
    .map_err(|error| decrypt_code(error.category()))?;
    Ok(serde_json::json!({
        "state": opened.state,
        "revision": opened.revision,
        "updatedAt": opened.updated_at,
    })
    .to_string())
}

/// Public summary of the profile stored for `ownerUserUuid`, or `null`.
///
/// The summary carries the ids and the public halves only: the profile record and every private
/// key stay inside the sealed store.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object,
/// [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
/// [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode, and the
/// storage codes of the sealed store.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_profile_load(params_json: String) -> Result<Option<String>, JsValue> {
    profile_load_params(&params_json).await.map_err(js_error)
}

async fn profile_load_params(raw: &str) -> Result<Option<String>, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(&map, &["ownerUserUuid", "profileId"])?;
    let params = parse_store_params(&map)?;
    let storage = open_store(params.profile_id).await?;
    profile_summary(&storage, params.owner_user_uuid).await
}

/// Validate one profile record and seal it into the store for `ownerUserUuid`.
///
/// The write is all-or-nothing: the record is decoded and its material derived before anything is
/// sealed, the stored envelope is authenticated before the revision is bumped, and a foreign or
/// corrupt stored profile is refused instead of overwritten. The result is `{ "revision": n }`.
///
/// The record carries no account id, so `ownerUserUuid` is the binding: the store seals the record
/// under that owner's AAD, and a read for another owner cannot authenticate.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidSessionState`] when `recordJson` is not a decodable profile
/// record, [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner,
/// [`FscpFacadeErrorCode::ForeignSealedState`] when the stored profile belongs to another owner,
/// and [`FscpFacadeErrorCode::SealedStateUnavailable`] when the sealed writer cannot run.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_profile_persist(params_json: String) -> Result<String, JsValue> {
    profile_persist_params(&params_json).await.map_err(js_error)
}

async fn profile_persist_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(&map, &["ownerUserUuid", "profileId", "recordJson"])?;
    let params = parse_store_params(&map)?;
    let record_json = required_str(&map, "recordJson")?;
    let mut storage = open_store(params.profile_id).await?;
    persist_profile_json(record_json, params.owner_user_uuid, &mut storage).await
}

/// Remove the stored profile of `ownerUserUuid`; an owner that is empty after normalisation is a
/// silent no-op, exactly like `clearFscpMaterialForUser`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and the storage
/// codes of the sealed store.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_profile_clear(params_json: String) -> Result<(), JsValue> {
    profile_clear_params(&params_json).await.map_err(js_error)
}

async fn profile_clear_params(raw: &str) -> Result<(), FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(&map, &["ownerUserUuid", "profileId"])?;
    let params = parse_store_params(&map)?;
    let mut storage = open_store(params.profile_id).await?;
    clear_profile(&mut storage, params.owner_user_uuid).await
}

/// Remove every sealed profile of one origin namespace.
///
/// The namespace is per origin (`client_state_envelope.md` §4), while a stored profile is AAD-bound
/// to its owner: after an account switch the new account cannot read the previous one's document.
/// The record is never exported back, so the client drops the document and migrates its own vault
/// record again. The previous account keeps its copy in the per-owner legacy vault.
///
/// # Trust boundary
///
/// Any script of the same origin can call this export and can already delete the state database
/// or its `CryptoKey` handles directly, so this is not an authorization gate; a caller-supplied
/// owner could not authenticate the call either. The host calls it on account switch after
/// `profileLoad` failed with `ForeignSealedState` (or on an explicit sign-out reset); the
/// owner-bound wipe is [`fscp_profile_clear`] (`documents/known/security.md`
/// `fscp-web-clear-exports`).
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and the sealed-store
/// codes when the document cannot be removed.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_profile_clear_all(params_json: String) -> Result<(), JsValue> {
    profile_clear_all_params(&params_json)
        .await
        .map_err(js_error)
}

async fn profile_clear_all_params(raw: &str) -> Result<(), FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(&map, &["profileId"])?;
    let profile_id = required_str(&map, "profileId")?;
    let mut storage = open_store(profile_id).await?;
    storage
        .clear_all_profiles()
        .await
        .map_err(|error| storage_code(&error))
}

/// Seal the stored profile into a password backup and return the payload JSON.
///
/// Rust reads the material: the caller passes no key. The plaintext is the bootstrap key-backup
/// plaintext of that material, so a password backup always describes the profile that is on this
/// device, and the AAD user id is the normalised owner.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`] when this namespace holds no profile,
/// [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode,
/// [`FscpFacadeErrorCode::BackupBuildFailed`] when the kernel refuses the KDF parameters or the
/// AEAD, and the storage codes of the sealed store.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_create_key_backup(params_json: String) -> Result<String, JsValue> {
    create_key_backup_params(&params_json)
        .await
        .map_err(js_error)
}

async fn create_key_backup_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_key_backup_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    sealed_key_backup_json(&owner_norm, &params, &material, &mut WebSecureRandom)
}

/// Decode and authenticate a password backup, then restore it into the sealed store.
///
/// The backup payload is opened first and the store is written last, so a wrong password, a
/// tampered body or a plaintext that is not restorable material leaves the stored profile exactly
/// as it was. The key material never leaves Rust: the result is the same public summary
/// [`fscp_profile_load`] returns plus the revision the sealed store wrote.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidBackupPayload`] when `payloadJson` is not a key-backup
/// payload, [`FscpFacadeErrorCode::BackupAuthFailed`] for a wrong password or a tampered body,
/// [`FscpFacadeErrorCode::BackupKdfFailed`] when Argon2id cannot run here,
/// [`FscpFacadeErrorCode::BackupMalformed`] when the authenticated plaintext is not restorable,
/// [`FscpFacadeErrorCode::InvalidOwner`] for an empty owner, and the sealed-store codes.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_restore_key_backup(params_json: String) -> Result<String, JsValue> {
    restore_key_backup_params(&params_json)
        .await
        .map_err(js_error)
}

async fn restore_key_backup_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(
        &map,
        &["ownerUserUuid", "profileId", "payloadJson", "password"],
    )?;
    let store = parse_store_params(&map)?;
    let payload_json = required_str(&map, "payloadJson")?;
    let password = required_str(&map, "password")?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    // Authenticate before the store is even opened: a failed restore cannot have written anything.
    let plaintext = decrypt_key_backup_payload(payload_json, password, &owner_norm)?;
    let mut storage = open_store(store.profile_id).await?;
    restore_into_store(store.owner_user_uuid, &plaintext, &mut storage).await
}

/// Public projection of the bootstrap key-backup plaintext of the stored profile.
///
/// The projection carries the epoch ids, the status, the epoch account identity public key and the
/// conversation-backup count. The two private halves of the plaintext stay in Rust: the sealed
/// backup entries build the plaintext themselves.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`]
/// and the storage codes of the sealed store.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_bootstrap_key_backup_plaintext(params_json: String) -> Result<String, JsValue> {
    bootstrap_plaintext_params(&params_json)
        .await
        .map_err(js_error)
}

async fn bootstrap_plaintext_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(&map, &["ownerUserUuid", "profileId"])?;
    let params = parse_store_params(&map)?;
    let owner_norm = owner_norm(params.owner_user_uuid)?;
    let storage = open_store(params.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    bootstrap_summary_json(&material)
}

/// Seal the stored profile into a recovery-phrase backup and return the payload JSON.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// [`FscpFacadeErrorCode::BackupBuildFailed`] and the storage codes of the sealed store.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_create_recovery_backup(params_json: String) -> Result<String, JsValue> {
    create_recovery_backup_params(&params_json)
        .await
        .map_err(js_error)
}

async fn create_recovery_backup_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_recovery_backup_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    sealed_recovery_backup_json(&owner_norm, &params, &material, &mut WebSecureRandom)
}

/// Decode and authenticate a recovery backup, then restore it into the sealed store.
///
/// Same pipeline as [`fscp_restore_key_backup`] with the recovery phrase as the key material: the
/// payload is opened before the store is written, so a wrong phrase leaves the stored profile
/// untouched, and only the public summary plus the revision crosses back to JavaScript.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidBackupPayload`], [`FscpFacadeErrorCode::BackupAuthFailed`]
/// for a wrong phrase or a tampered body, [`FscpFacadeErrorCode::BackupKdfFailed`],
/// [`FscpFacadeErrorCode::BackupMalformed`] for a plaintext that is not restorable,
/// [`FscpFacadeErrorCode::InvalidOwner`] and the sealed-store codes.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_restore_recovery_backup(params_json: String) -> Result<String, JsValue> {
    restore_recovery_backup_params(&params_json)
        .await
        .map_err(js_error)
}

async fn restore_recovery_backup_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(
        &map,
        &[
            "ownerUserUuid",
            "profileId",
            "payloadJson",
            "recoveryPhrase",
        ],
    )?;
    let store = parse_store_params(&map)?;
    let payload_json = required_str(&map, "payloadJson")?;
    let recovery_phrase = required_str(&map, "recoveryPhrase")?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    // Authenticate before the store is even opened: a failed restore cannot have written anything.
    let plaintext = decrypt_recovery_backup_payload(payload_json, recovery_phrase, &owner_norm)?;
    let mut storage = open_store(store.profile_id).await?;
    restore_into_store(store.owner_user_uuid, &plaintext, &mut storage).await
}

/// Generate one 12-word recovery phrase from the platform entropy source.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::RandomUnavailable`] when the entropy source fails.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_recovery_phrase_generate() -> Result<String, JsValue> {
    recovery_phrase_from_rng(&mut WebSecureRandom).map_err(js_error)
}

/// Normalise a recovery phrase (lowercase, single spaces, trimmed).
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_recovery_phrase_normalize(input: &str) -> String {
    normalize_recovery_phrase(input)
}

/// Validate a recovery phrase the way `validateRecoveryPhrase` does.
///
/// The result is data, not an error: `null` means the phrase is well-formed, and a string is the
/// exact UI message of the kernel for the first problem (empty input, wrong word count, a word
/// outside the wordlist). The message is rendered by the caller, so it crosses the boundary as a
/// value and never as a thrown code.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_recovery_phrase_validate(input: &str) -> Option<String> {
    validate_recovery_phrase(input)
}

/// Build a signed v1 DM wire from the stored profile of `ownerUserUuid`.
///
/// Exactly one of `messageBody` (one text block) and `messagePayload` (a raw plaintext object:
/// blocks, reply, media) must be set. Material and the sender agreement key stay in Rust: the
/// caller passes ids only, and the receiver publishes the agreement public key it is addressed to.
/// `senderUserUuid` must be the stored owner: it is the id the envelope claims and signs, so the
/// facade refuses any other account with [`FscpFacadeErrorCode::InvalidBuildInput`] instead of
/// writing a self-signed inconsistency.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] for a malformed id, key or timestamp,
/// [`FscpFacadeErrorCode::InvalidBuildInput`] when the sender is not the stored owner, and for
/// a `messageBody`/`messagePayload` pair that is not exactly one of the two,
/// [`FscpFacadeErrorCode::ProfileNotStored`] when this namespace holds no profile,
/// [`FscpFacadeErrorCode::InvalidSessionState`] when the stored record does not decode,
/// [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
/// [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_build_dm_envelope(params_json: String) -> Result<String, JsValue> {
    build_dm_params(&params_json).await.map_err(js_error)
}

async fn build_dm_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_dm_build_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    // The stored material signs as its owner: the DM read pins the expected sender id, but the
    // build must not be able to attribute the wire to another account in the first place.
    if parse_wire_uuid(params.sender_user_uuid)? != parse_wire_uuid(&owner_norm)? {
        return Err(FscpFacadeErrorCode::InvalidBuildInput);
    }
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    build_dm_wire(
        &mut WebSecureRandom,
        &material,
        &DmEnvelopeInput {
            sender_user_uuid: params.sender_user_uuid,
            receiver_user_uuid: params.receiver_user_uuid,
            receiver_agreement_public_key_base64_url: params
                .receiver_agreement_public_key_base64_url,
            body: params.message_body,
            payload: params.message_payload.as_ref(),
            message_uuid: params.message_uuid,
            message_key_id: params.message_key_id,
            created_at: params.created_at,
        },
    )
}

/// Open one DM wire with the stored profile and no sender pin.
///
/// This entry exists for the chat-list preview and the thread warm-up: both decrypt a wire that the
/// list endpoint already bound to a conversation, and neither renders a message. Thread rendering
/// keeps the pinned [`FscpSessionState::open`], which rejects a sender that differs from the
/// caller's expectation.
///
/// The result is `{ "plaintextJson": …, "envelopeJson": … }`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// the storage codes of the sealed store and the decrypt categories of the wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_open_dm_envelope_unpinned(params_json: String) -> Result<String, JsValue> {
    open_dm_unpinned_params(&params_json)
        .await
        .map_err(js_error)
}

async fn open_dm_unpinned_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_dm_open_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    open_dm_unpinned_json(&material, &params)
}

/// Build one signed group wire from the stored profile of `ownerUserUuid`.
///
/// The sender always receives a self-copy recipient row; the caller supplies the other members'
/// agreement public keys. Exactly one of `messageBody` and `messagePayload` must be set.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`],
/// [`FscpFacadeErrorCode::InvalidBuildInput`] when the roster exceeds the v1 limit,
/// [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
/// [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_build_group_envelope(params_json: String) -> Result<String, JsValue> {
    build_group_params(&params_json).await.map_err(js_error)
}

async fn build_group_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_group_wire_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    build_group_wire(&mut WebSecureRandom, &owner_norm, &material, &params)
}

/// Open one group wire addressed to `viewerUserUuid`.
///
/// The result mirrors `FscpGroupDecryptedMessage`: `plaintext`, `conversationUuid`, `messageUuid`,
/// `senderUserUuid` and `createdAt`.
///
/// v1 group wires authenticate the sender key embedded in the wire, not the account binding: the
/// caller must check `senderUserUuid` against the roster it trusts. The build side binds the sender
/// to the stored owner, so a profile cannot mint a wire attributed to another member.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// the storage codes of the sealed store and the decrypt categories of the wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_open_group_envelope(params_json: String) -> Result<String, JsValue> {
    open_group_params(&params_json).await.map_err(js_error)
}

async fn open_group_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    reject_unknown_fields(
        &map,
        &["ownerUserUuid", "profileId", "wire", "viewerUserUuid"],
    )?;
    let params = parse_store_params(&map)?;
    let wire = required_str(&map, "wire")?;
    let viewer = required_str(&map, "viewerUserUuid")?;
    let owner_norm = owner_norm(params.owner_user_uuid)?;
    let storage = open_store(params.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    open_group_wire_json(&material, wire, viewer)
}

/// Build one signed organizer wire from the stored profile of `ownerUserUuid`.
///
/// `revision` is the caller's `current + 1`; `updatedAt` and `nowMs` are injected because the
/// facade reads no ambient clock.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidBuildInput`] for a revision below 1, a state over the v1
/// entity limit or a state that is not `chat-organizer` v1,
/// [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// [`FscpFacadeErrorCode::SigningKeyUnavailable`] and
/// [`FscpFacadeErrorCode::EnvelopeBuildFailed`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_build_organizer_envelope(params_json: String) -> Result<String, JsValue> {
    build_organizer_params(&params_json).await.map_err(js_error)
}

async fn build_organizer_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_organizer_wire_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    build_organizer_wire(&mut WebSecureRandom, &owner_norm, &material, &params)
}

/// Open one organizer wire owned by `ownerUserUuid`.
///
/// `createdAtMs` and `clientUpdatedAt` are the deterministic defaults for a state that omits those
/// fields; the facade reads no ambient clock.
///
/// The result is `{ "state": …, "revision": n, "updatedAt": … }`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::ProfileNotStored`], [`FscpFacadeErrorCode::InvalidSessionState`],
/// the storage codes of the sealed store and the decrypt categories of the wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_open_organizer_envelope(params_json: String) -> Result<String, JsValue> {
    open_organizer_params(&params_json).await.map_err(js_error)
}

async fn open_organizer_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let map = params_object(raw)?;
    let store = parse_store_params(&map)?;
    let params = parse_organizer_open_params(&map)?;
    let owner_norm = owner_norm(store.owner_user_uuid)?;
    let storage = open_store(store.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    open_organizer_wire_json(&owner_norm, &material, &params)
}

/// Preview text of one message plaintext (`plaintextToPreview`).
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::MalformedPlaintext`] when the JSON is not a message plaintext.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_plaintext_preview(plaintext_json: &str) -> Result<String, JsValue> {
    plaintext_preview_json(plaintext_json).map_err(js_error)
}

/// `conversationUuid` of the 1:1 conversation of two users, in either order.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::InvalidEnvelopeInput`] when an id is not a UUID.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_dm_conversation_uuid(
    owner_user_uuid: &str,
    peer_user_uuid: &str,
) -> Result<String, JsValue> {
    dm_conversation_uuid_value(owner_user_uuid, peer_user_uuid).map_err(js_error)
}

/// Whether the payload is a `fscp1:` DM wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_is_dm_wire(payload: Option<String>) -> bool {
    is_fscp_wire_payload(payload.as_deref())
}

/// Whether the payload is a `fscpg1:` group wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_is_group_wire(payload: Option<String>) -> bool {
    is_fscp_group_wire_payload(payload.as_deref())
}

/// Whether the payload is a `fscporg1:` organizer wire.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
#[must_use]
pub fn fscp_is_organizer_wire(payload: Option<String>) -> bool {
    is_fscp_organizer_wire_payload(payload.as_deref())
}

// ── Transport-bound orchestration (ABI 4) ────────────────────────────────────
//
// Every entry below drives the `flora-client-fscp` orchestration over the one JS transport seam
// (`super::fscp_transport`). Rust reads the sealed profile, decides, publishes and uploads; the
// caller receives public status JSON only.

/// Inputs of [`fscp_resolve_material`].
struct ResolveMaterialParams {
    owner_user_uuid: String,
    profile_id: String,
    account_password: Option<String>,
    prefer_backup_over_local: bool,
    force_restore_from_backup_on_login: bool,
}

/// Account password of a transport entry: trimmed, and an empty secret is "no password" (the TS
/// `password.trim()` rule the orchestration applies to the login sync).
fn account_password(map: &Map<String, Value>) -> Result<Option<String>, FscpFacadeErrorCode> {
    Ok(optional_str(map, "accountPassword")?
        .map(str::trim)
        .filter(|password| !password.is_empty())
        .map(str::to_owned))
}

fn parse_resolve_material_params(
    map: &Map<String, Value>,
) -> Result<ResolveMaterialParams, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "accountPassword",
            "preferBackupOverLocal",
            "forceRestoreFromBackupOnLogin",
        ],
    )?;
    Ok(ResolveMaterialParams {
        owner_user_uuid: required_str(map, "ownerUserUuid")?.to_owned(),
        profile_id: required_str(map, "profileId")?.to_owned(),
        account_password: account_password(map)?,
        prefer_backup_over_local: optional_bool(map, "preferBackupOverLocal")?.unwrap_or(false),
        force_restore_from_backup_on_login: optional_bool(map, "forceRestoreFromBackupOnLogin")?
            .unwrap_or(false),
    })
}

/// Inputs of [`fscp_sync_on_login`].
struct SyncOnLoginParams {
    owner_user_uuid: String,
    profile_id: String,
    account_password: Option<String>,
    auto_publish_on_mismatch: bool,
    prefer_backup_over_local: bool,
    force_restore_from_backup_on_login: bool,
    skip_key_backup_upload: bool,
    authoritative_overwrite: bool,
}

fn parse_sync_on_login_params(
    map: &Map<String, Value>,
) -> Result<SyncOnLoginParams, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "accountPassword",
            "autoPublishOnMismatch",
            "preferBackupOverLocal",
            "forceRestoreFromBackupOnLogin",
            "skipKeyBackupUpload",
            "authoritativeOverwrite",
        ],
    )?;
    Ok(SyncOnLoginParams {
        owner_user_uuid: required_str(map, "ownerUserUuid")?.to_owned(),
        profile_id: required_str(map, "profileId")?.to_owned(),
        account_password: account_password(map)?,
        // The TS default: a `key_mismatch` may be auto-published when the caller allows it.
        auto_publish_on_mismatch: optional_bool(map, "autoPublishOnMismatch")?.unwrap_or(true),
        prefer_backup_over_local: optional_bool(map, "preferBackupOverLocal")?.unwrap_or(false),
        force_restore_from_backup_on_login: optional_bool(map, "forceRestoreFromBackupOnLogin")?
            .unwrap_or(false),
        skip_key_backup_upload: optional_bool(map, "skipKeyBackupUpload")?.unwrap_or(false),
        authoritative_overwrite: optional_bool(map, "authoritativeOverwrite")?.unwrap_or(false),
    })
}

/// Inputs of [`fscp_ensure_key_backup`].
struct EnsureKeyBackupParams {
    owner_user_uuid: String,
    profile_id: String,
    account_password: Option<String>,
    authoritative_overwrite: bool,
}

fn parse_ensure_key_backup_params(
    map: &Map<String, Value>,
) -> Result<EnsureKeyBackupParams, FscpFacadeErrorCode> {
    reject_unknown_fields(
        map,
        &[
            "ownerUserUuid",
            "profileId",
            "accountPassword",
            "authoritativeOverwrite",
        ],
    )?;
    Ok(EnsureKeyBackupParams {
        owner_user_uuid: required_str(map, "ownerUserUuid")?.to_owned(),
        profile_id: required_str(map, "profileId")?.to_owned(),
        account_password: account_password(map)?,
        // True only where the password was just proven current (`e2e_security.md` §570); a plain
        // session or an inline unlock passes false, so the entry cannot clobber a newer backup.
        authoritative_overwrite: optional_bool(map, "authoritativeOverwrite")?.unwrap_or(false),
    })
}

/// Server backup revision the resolve read, when it read one.
///
/// `flora-client-fscp` keeps its own reader crate-private, so this public projection repeats its
/// two-key lookup (`backupRevision`, then `BackupRevision`) and reports nothing when the payload
/// carries neither. The value is a server revision, not key material.
fn read_backup_revision(read: &FscpReadSnapshot) -> Option<u64> {
    let raw = read.backup.as_ref()?.raw()?;
    ["backupRevision", "BackupRevision"]
        .iter()
        .find_map(|key| raw.get(*key).and_then(Value::as_u64))
}

/// Public projection of one bootstrap result.
///
/// Ids and public halves only: the material stays in Rust and the record is dropped with the
/// result. `reason` is the operation the server still owes (`publish` / `sync_device_uuid`), and
/// `read` is present only when the caller has a read snapshot (the resolve).
fn bootstrap_projection_value(
    bootstrap: &FscpBootstrapResult,
    read: Option<&FscpReadSnapshot>,
) -> Result<Value, FscpFacadeErrorCode> {
    let mut map = Map::new();
    map.insert(
        "status".to_owned(),
        Value::String(bootstrap.status.as_str().to_owned()),
    );
    if let Some(pending) = bootstrap.pending_operation {
        map.insert(
            "reason".to_owned(),
            Value::String(pending.as_str().to_owned()),
        );
    }
    if let Some(failure) = bootstrap.failure {
        map.insert(
            "failureClass".to_owned(),
            Value::String(failure.as_str().to_owned()),
        );
    }
    map.insert(
        "hasLocalMaterial".to_owned(),
        Value::Bool(bootstrap.material.is_some()),
    );
    if let Some(material) = bootstrap.material.as_ref() {
        let signing = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key())
            .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
        map.insert(
            "deviceKeyId".to_owned(),
            material
                .device_uuid_from_server()
                .map_or(Value::Null, |id| Value::String(id.to_owned())),
        );
        map.insert(
            "keyEpochId".to_owned(),
            Value::String(BOOTSTRAP_KEY_EPOCH_ID.to_string()),
        );
        map.insert(
            "agreementPublicKeyBase64Url".to_owned(),
            Value::String(agreement_public_key_base64_url(material)),
        );
        map.insert(
            "signingPublicKeyBase64Url".to_owned(),
            Value::String(base64url::encode(signing.public_key().as_bytes())),
        );
    }
    if let Some(read) = read {
        if let Some(revision) = read_backup_revision(read) {
            map.insert("backupRevision".to_owned(), Value::Number(revision.into()));
        }
        map.insert(
            "read".to_owned(),
            serde_json::json!({
                "e2eState": read.e2e_state.is_some(),
                "backup": read.backup.is_some(),
            }),
        );
    }
    Ok(Value::Object(map))
}

/// Whether a hard orchestration failure is a local fault (sealed store or entropy) rather than a
/// server-side one.
fn is_local_fault<E>(error: &FscpBootstrapError<E>) -> bool {
    matches!(
        error,
        FscpBootstrapError::Storage(_) | FscpBootstrapError::RandomSource(_)
    )
}

/// Map a local orchestration fault onto its frozen facade code.
fn bootstrap_code<S>(error: &FscpBootstrapError<S::Error>) -> FscpFacadeErrorCode
where
    S: FacadeStore,
{
    match error {
        FscpBootstrapError::Storage(FscpKeyMaterialError::Storage(error)) => S::error_code(error),
        FscpBootstrapError::Storage(FscpKeyMaterialError::EmptyOwner) => {
            FscpFacadeErrorCode::InvalidOwner
        }
        FscpBootstrapError::Storage(FscpKeyMaterialError::Material(_)) => {
            FscpFacadeErrorCode::InvalidSessionState
        }
        FscpBootstrapError::RandomSource(_) => FscpFacadeErrorCode::RandomUnavailable,
        FscpBootstrapError::Build(_) => FscpFacadeErrorCode::BackupBuildFailed,
        FscpBootstrapError::Operation(_) | FscpBootstrapError::MalformedServerPublicKey(_) => {
            FscpFacadeErrorCode::OrchestrationFailed
        }
        // `FscpBootstrapError` is non-exhaustive: a hard fault this profile cannot classify is
        // reported as the sealed-store seam instead of inventing a code.
        _ => FscpFacadeErrorCode::SealedStateUnavailable,
    }
}

/// Drive one resolve and return its public projection.
async fn resolve_material_json<S, T, C, Sl, R>(
    storage: &mut S,
    api: &WebE2eApi<T>,
    clock: &C,
    sleeper: &Sl,
    rng: &mut R,
    input: &ResolveMaterialParams,
) -> Result<String, FscpFacadeErrorCode>
where
    S: FacadeStore,
    T: JsTransport,
    C: Clock,
    Sl: Sleeper,
    R: Rng,
{
    let serializer = WebLocksExecutor;
    let retry = FscpRetryOptions::default();
    let outcome = resolve_fscp_material_on_device(
        FscpResolvePorts {
            api,
            storage,
            serializer: &serializer,
            clock,
            sleeper,
            rng,
            retry_options: &retry,
            observer: &(),
        },
        FscpResolveOptions {
            owner_user_uuid: &input.owner_user_uuid,
            account_password: input.account_password.as_deref(),
            prefer_backup_over_local: input.prefer_backup_over_local,
            force_restore_from_backup_on_login: input.force_restore_from_backup_on_login,
            // The default budget starts inside the owner gate, as the TS does.
            deadline: None,
        },
    )
    .await;

    if api.took_invalid_response() {
        return Err(FscpFacadeErrorCode::TransportResponseInvalid);
    }
    let value = match outcome {
        Ok(outcome) => bootstrap_projection_value(&outcome.bootstrap, Some(&outcome.reads))?,
        Err(error) if is_local_fault(&error) => return Err(bootstrap_code::<S>(&error)),
        // The resolve folds every server-side fault into a soft status itself; this arm only keeps
        // the contract if a new hard, non-local variant ever appears.
        Err(error) => {
            let bootstrap = restore_failure_result(&error, None, None);
            bootstrap_projection_value(&bootstrap, None)?
        }
    };
    Ok(value.to_string())
}

/// Drive one login sync and return its public projection.
async fn sync_on_login_json<S, T, C, Sl, R>(
    storage: &mut S,
    api: &WebE2eApi<T>,
    clock: &C,
    sleeper: &Sl,
    rng: &mut R,
    input: &SyncOnLoginParams,
) -> Result<String, FscpFacadeErrorCode>
where
    S: FacadeStore,
    T: JsTransport,
    C: Clock,
    Sl: Sleeper,
    R: Rng,
{
    let serializer = WebLocksExecutor;
    let retry = FscpRetryOptions::default();
    let result = sync_fscp_on_login(
        FscpSyncPorts {
            api,
            storage,
            serializer: &serializer,
            clock,
            sleeper,
            rng,
            retry_options: &retry,
            observer: &(),
        },
        FscpSyncOnLoginOptions {
            owner_user_uuid: &input.owner_user_uuid,
            account_password: input.account_password.as_deref(),
            auto_publish_on_mismatch: input.auto_publish_on_mismatch,
            prefer_backup_over_local: input.prefer_backup_over_local,
            force_restore_from_backup_on_login: input.force_restore_from_backup_on_login,
            skip_key_backup_upload: input.skip_key_backup_upload,
            authoritative_overwrite: input.authoritative_overwrite,
        },
    )
    .await;

    if api.took_invalid_response() {
        return Err(FscpFacadeErrorCode::TransportResponseInvalid);
    }
    let (bootstrap, uploaded, skipped) = match result {
        Ok(result) => (
            result.bootstrap,
            result.backup_uploaded,
            result.backup_skipped_reason,
        ),
        Err(error) => return Err(bootstrap_code::<S>(&error)),
    };

    let mut map = Map::new();
    map.insert(
        "bootstrap".to_owned(),
        bootstrap_projection_value(&bootstrap, None)?,
    );
    map.insert("backupUploaded".to_owned(), Value::Bool(uploaded));
    if let Some(reason) = skipped {
        map.insert(
            "skipReason".to_owned(),
            Value::String(reason.as_str().to_owned()),
        );
    }
    Ok(Value::Object(map).to_string())
}

/// Create or heal the server password backup from the stored profile.
async fn ensure_key_backup_json<S, T, C, Sl, R>(
    storage: &S,
    api: &WebE2eApi<T>,
    clock: &C,
    sleeper: &Sl,
    rng: &mut R,
    input: &EnsureKeyBackupParams,
) -> Result<String, FscpFacadeErrorCode>
where
    S: FacadeStore,
    T: JsTransport,
    C: Clock,
    Sl: Sleeper,
    R: Rng,
{
    let owner = owner_norm(&input.owner_user_uuid)?;
    let material = load_material(storage, &owner).await?;
    let retry = FscpRetryOptions::default();
    let deadline = create_fscp_deadline(clock);
    let outcome = ensure_key_backup_on_server(
        FscpEnsurePorts {
            api,
            sleeper,
            rng,
            retry_options: &retry,
            observer: &(),
        },
        FscpEnsureOptions {
            owner_user_uuid: &owner,
            // The blank value is the ensure's own "no password" guard.
            account_password: input.account_password.as_deref().unwrap_or(""),
            material: &material,
            // The caller owns the proof: only a call made right after a login or at registration
            // passes true (`e2e_security.md` section 570); a live session or inline unlock leaves it
            // false, so a newer backup read as `unreadable` is never overwritten.
            authoritative_overwrite: input.authoritative_overwrite,
            known_e2e_state: None,
            known_backup: None,
        },
        deadline,
    )
    .await;

    if api.took_invalid_response() {
        return Err(FscpFacadeErrorCode::TransportResponseInvalid);
    }
    let (uploaded, skipped) = match outcome {
        Ok(FscpEnsureOutcome::Uploaded) => (true, None),
        Ok(FscpEnsureOutcome::Skipped(reason)) => (false, Some(reason)),
        // A build refusal is a local fault the caller can act on (entropy, KDF parameters, AEAD),
        // so it keeps its own code instead of becoming a skip.
        Err(FscpEnsureError::Build(_)) => return Err(FscpFacadeErrorCode::BackupBuildFailed),
        // A transport or server-key fault is not a domain skip: the TS entry rejects its promise
        // here, so the caller retries or reports it.
        Err(FscpEnsureError::Operation(_) | FscpEnsureError::MalformedServerPublicKey(_)) => {
            return Err(FscpFacadeErrorCode::OrchestrationFailed);
        }
        // Non-exhaustive: a future variant is a hard failure the caller must handle.
        Err(_) => return Err(FscpFacadeErrorCode::OrchestrationFailed),
    };

    // `backupRevision` is deliberately absent: `FscpEnsureOutcome` carries no revision, and the
    // entry does not re-read the server after the write.
    let mut map = Map::new();
    map.insert("uploaded".to_owned(), Value::Bool(uploaded));
    if let Some(reason) = skipped {
        map.insert(
            "skipReason".to_owned(),
            Value::String(reason.as_str().to_owned()),
        );
    }
    Ok(Value::Object(map).to_string())
}

/// Drive one epoch check and return the transport envelope of its answer.
///
/// The success answer is `{"ok": true, "body": <server body>}`; a transport failure is reported
/// with the same envelope the host uses (`network` / `deadline` / `protocol` / `{"status": n}`),
/// because the caller treats "unknown" as a reason to skip the check rather than an error and the
/// frozen code table has no transport code. A malformed host answer stays code 34.
async fn check_epoch_json<T: JsTransport>(
    api: &WebE2eApi<T>,
    payload: &Value,
) -> Result<String, FscpFacadeErrorCode> {
    match api.check_fscp_epoch(payload).await {
        Ok(body) => Ok(serde_json::json!({ "ok": true, "body": body }).to_string()),
        Err(_) if api.took_invalid_response() => Err(FscpFacadeErrorCode::TransportResponseInvalid),
        Err(error) => Ok(transport_failure_json(&error)),
    }
}

/// The host envelope of one transport failure.
fn transport_failure_json(error: &TransportError) -> String {
    let envelope = match error {
        TransportError::Network => serde_json::json!({ "ok": false, "error": "network" }),
        TransportError::Deadline => serde_json::json!({ "ok": false, "error": "deadline" }),
        TransportError::Protocol => serde_json::json!({ "ok": false, "error": "protocol" }),
        TransportError::Status { status } => {
            serde_json::json!({ "ok": false, "error": { "status": status } })
        }
        // Non-exhaustive: an unknown transport cause is unclassified, never retried.
        _ => serde_json::json!({ "ok": false, "error": "protocol" }),
    };
    envelope.to_string()
}

/// Store the host transport callback of this JS realm (`setTransport` in the TS wrapper).
///
/// The host callback takes the request JSON string and resolves with the response JSON string; see
/// [`super::fscp_transport`] for the frozen envelope. Called once at app start.
#[cfg(feature = "bindings")]
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub fn fscp_transport_set(callback: js_sys::Function) {
    super::fscp_transport::set_transport(callback);
}

/// Resolve what this device should do about the account's E2E keys, over the host transport.
///
/// Runs the full `flora-client-fscp` resolve with the sealed store, the per-owner Web Lock, the
/// platform clock/RNG and the default retry budget. The material stays in Rust: the result is the
/// public projection (status, failure class, device/epoch ids, public halves, read flags); no key
/// bytes and no state blob cross the boundary.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::TransportNotConfigured`] when the host never configured the seam
/// (before the store is opened), [`FscpFacadeErrorCode::InvalidParams`] for a malformed params
/// object, [`FscpFacadeErrorCode::TransportResponseInvalid`] when the host answered garbage, and the
/// sealed-store / entropy codes of a local fault.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_resolve_material(params_json: String) -> Result<String, JsValue> {
    resolve_material_params(&params_json)
        .await
        .map_err(js_error)
}

async fn resolve_material_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let api = super::fscp_transport::configured_api()
        .ok_or(FscpFacadeErrorCode::TransportNotConfigured)?;
    let map = params_object(raw)?;
    let input = parse_resolve_material_params(&map)?;
    let mut storage = open_store(&input.profile_id).await?;
    let clock = WebClock;
    let sleeper = WebSleeper;
    let mut rng = WebRng;
    resolve_material_json(&mut storage, &api, &clock, &sleeper, &mut rng, &input).await
}

/// Resolve the device material, then heal or create the server password backup.
///
/// This is `syncFscpOnLogin`: the resolve followed by the ensure under one budget. The ensure's own
/// failures stay the soft `backupUploaded: false` + skip reason the TS catches; a publish or
/// retry-pending fault is awaited outside that catch in the kernel and therefore throws
/// [`FscpFacadeErrorCode::OrchestrationFailed`], exactly like the TS promise rejects.
///
/// # Errors
///
/// Throws the same codes as [`fscp_resolve_material`], plus
/// [`FscpFacadeErrorCode::OrchestrationFailed`] for a hard publish/retry-pending failure.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_sync_on_login(params_json: String) -> Result<String, JsValue> {
    sync_on_login_params(&params_json).await.map_err(js_error)
}

async fn sync_on_login_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let api = super::fscp_transport::configured_api()
        .ok_or(FscpFacadeErrorCode::TransportNotConfigured)?;
    let map = params_object(raw)?;
    let input = parse_sync_on_login_params(&map)?;
    let mut storage = open_store(&input.profile_id).await?;
    let clock = WebClock;
    let sleeper = WebSleeper;
    let mut rng = WebRng;
    sync_on_login_json(&mut storage, &api, &clock, &sleeper, &mut rng, &input).await
}

/// Create or heal the server password backup from the material stored on this device.
///
/// The entry reads the sealed profile, confirms the server-published agreement key is this
/// device's, and writes only when the password and the authority guards pass — the ordered checks
/// of `ensure_key_backup_on_server`. `authoritativeOverwrite` is `true` only where the password was
/// just proven current (`e2e_security.md` §570). The result is `{uploaded, skipReason?}`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::BackupBuildFailed`] for a local build refusal and
/// [`FscpFacadeErrorCode::OrchestrationFailed`] for a transport or server-key fault (the TS entry
/// rejects its promise at that point), plus [`FscpFacadeErrorCode::ProfileNotStored`] when the
/// namespace holds no profile and the seam / sealed-store codes described on
/// [`fscp_resolve_material`].
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_ensure_key_backup(params_json: String) -> Result<String, JsValue> {
    ensure_key_backup_params(&params_json)
        .await
        .map_err(js_error)
}

async fn ensure_key_backup_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let api = super::fscp_transport::configured_api()
        .ok_or(FscpFacadeErrorCode::TransportNotConfigured)?;
    let map = params_object(raw)?;
    let input = parse_ensure_key_backup_params(&map)?;
    let storage = open_store(&input.profile_id).await?;
    let clock = WebClock;
    let sleeper = WebSleeper;
    let mut rng = WebRng;
    ensure_key_backup_json(&storage, &api, &clock, &sleeper, &mut rng, &input).await
}

/// `POST` the FSCP epoch check and return the answer envelope.
///
/// The only transport entry that needs no stored profile: `ownerUserUuid` and `profileId` are part
/// of the uniform params shape (and are validated as such), while the host owns the route, the
/// session and the CSRF token. The success answer is `{"ok": true, "body": <server body>}`; a
/// transport failure is reported with the same envelope the host uses, so the caller can skip the
/// check on an unknown answer.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::TransportNotConfigured`] when the host never configured the seam,
/// [`FscpFacadeErrorCode::InvalidParams`] for a malformed params object and
/// [`FscpFacadeErrorCode::TransportResponseInvalid`] when the host answered garbage.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_check_epoch(params_json: String) -> Result<String, JsValue> {
    check_epoch_params(&params_json).await.map_err(js_error)
}

async fn check_epoch_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let api = super::fscp_transport::configured_api()
        .ok_or(FscpFacadeErrorCode::TransportNotConfigured)?;
    let map = params_object(raw)?;
    let payload = parse_check_epoch_params(&map)?;
    check_epoch_json(&api, payload).await
}

/// Shape of the epoch-check params: the profile reference is carried for the uniform wrapper and
/// the host owns the authentication of the route.
fn parse_check_epoch_params(map: &Map<String, Value>) -> Result<&Value, FscpFacadeErrorCode> {
    reject_unknown_fields(map, &["ownerUserUuid", "profileId", "payload"])?;
    required_str(map, "ownerUserUuid")?;
    required_str(map, "profileId")?;
    map.get("payload").ok_or(FscpFacadeErrorCode::InvalidParams)
}

/// One `wraps[]` row of the disclosure as the facade reads it.
struct FrankingWrapRow {
    device_uuid: String,
    wrapped_key: String,
}

/// One `ownItems[]` row of `wrapTargets` as the facade reads it.
struct FrankingOwnItemRow {
    device_uuid: String,
    agreement_public_key_base64_url: String,
}

/// Inputs of [`fscp_review_franking_disclosure`]; owned because the store load is awaited.
struct FrankingReviewInput {
    owner_user_uuid: String,
    profile_id: String,
    persisted_message_uuid: String,
    viewer_user_uuid: String,
    disclosure_ciphertext: String,
    wraps: Vec<FrankingWrapRow>,
    own_items: Vec<FrankingOwnItemRow>,
    server_franking_public_key_base64_url: String,
}

/// Cap on the franking reviewer input. `profileId` is a short origin namespace id.
const FRANKING_PROFILE_ID_MAX_CHARS: usize = 128;

fn franking_row_str(
    object: &Map<String, Value>,
    key: &str,
    max_len: usize,
) -> Result<String, FscpFacadeErrorCode> {
    let value = required_str(object, key).map_err(|_| FscpFacadeErrorCode::InvalidFrankingInput)?;
    if value.len() > max_len {
        return Err(FscpFacadeErrorCode::InvalidFrankingInput);
    }
    Ok(value.to_owned())
}

fn franking_wrap_rows(value: Option<&Value>) -> Result<Vec<FrankingWrapRow>, FscpFacadeErrorCode> {
    let rows = value
        .and_then(Value::as_array)
        .ok_or(FscpFacadeErrorCode::InvalidFrankingInput)?;
    if rows.len() > FSCP_FRANKING_MAX_WRAP_ROWS {
        return Err(FscpFacadeErrorCode::InvalidFrankingInput);
    }
    rows.iter()
        .map(|row| {
            let object = row
                .as_object()
                .ok_or(FscpFacadeErrorCode::InvalidFrankingInput)?;
            Ok(FrankingWrapRow {
                device_uuid: franking_row_str(object, "deviceUuid", FSCP_FRANKING_MAX_UUID_CHARS)?,
                wrapped_key: franking_row_str(
                    object,
                    "wrappedKey",
                    FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
                )?,
            })
        })
        .collect()
}

fn franking_own_item_rows(
    value: Option<&Value>,
) -> Result<Vec<FrankingOwnItemRow>, FscpFacadeErrorCode> {
    let rows = value
        .and_then(Value::as_array)
        .ok_or(FscpFacadeErrorCode::InvalidFrankingInput)?;
    if rows.len() > FSCP_FRANKING_MAX_OWN_ITEM_ROWS {
        return Err(FscpFacadeErrorCode::InvalidFrankingInput);
    }
    rows.iter()
        .map(|row| {
            let object = row
                .as_object()
                .ok_or(FscpFacadeErrorCode::InvalidFrankingInput)?;
            Ok(FrankingOwnItemRow {
                device_uuid: franking_row_str(object, "deviceUuid", FSCP_FRANKING_MAX_UUID_CHARS)?,
                agreement_public_key_base64_url: franking_row_str(
                    object,
                    "agreementPublicKeyBase64Url",
                    FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS,
                )?,
            })
        })
        .collect()
}

fn parse_franking_review_input(raw: &str) -> Result<FrankingReviewInput, FscpFacadeErrorCode> {
    let map = params_object(raw).map_err(|_| FscpFacadeErrorCode::InvalidFrankingInput)?;
    reject_unknown_fields(
        &map,
        &[
            "ownerUserUuid",
            "profileId",
            "persistedMessageUuid",
            "viewerUserUuid",
            "disclosureCiphertext",
            "wraps",
            "ownItems",
            "serverFrankingPublicKeyBase64Url",
        ],
    )
    .map_err(|_| FscpFacadeErrorCode::InvalidFrankingInput)?;
    let store = parse_store_params(&map).map_err(|_| FscpFacadeErrorCode::InvalidFrankingInput)?;
    if store.owner_user_uuid.len() > FSCP_FRANKING_MAX_UUID_CHARS
        || store.profile_id.len() > FRANKING_PROFILE_ID_MAX_CHARS
    {
        return Err(FscpFacadeErrorCode::InvalidFrankingInput);
    }
    Ok(FrankingReviewInput {
        owner_user_uuid: store.owner_user_uuid.to_owned(),
        profile_id: store.profile_id.to_owned(),
        persisted_message_uuid: franking_row_str(
            &map,
            "persistedMessageUuid",
            FSCP_FRANKING_MAX_UUID_CHARS,
        )?,
        viewer_user_uuid: franking_row_str(&map, "viewerUserUuid", FSCP_FRANKING_MAX_UUID_CHARS)?,
        disclosure_ciphertext: franking_row_str(
            &map,
            "disclosureCiphertext",
            FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS,
        )?,
        wraps: franking_wrap_rows(map.get("wraps"))?,
        own_items: franking_own_item_rows(map.get("ownItems"))?,
        server_franking_public_key_base64_url: franking_row_str(
            &map,
            "serverFrankingPublicKeyBase64Url",
            FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS,
        )?,
    })
}

fn franking_review_code(error: FrankingReviewError) -> FscpFacadeErrorCode {
    match error {
        FrankingReviewError::NoDeviceWrap => FscpFacadeErrorCode::FrankingNoDeviceWrap,
        FrankingReviewError::InvalidServerKey | FrankingReviewError::InputTooLarge => {
            FscpFacadeErrorCode::InvalidFrankingInput
        }
        FrankingReviewError::WrapRejected | FrankingReviewError::InvalidDisclosure => {
            FscpFacadeErrorCode::FrankingReviewFailed
        }
    }
}

fn franking_missing_field_name(field: FrankingComplaintMissingFieldV1) -> &'static str {
    match field {
        FrankingComplaintMissingFieldV1::FrankingKeyBase64Url => "frankingKeyBase64Url",
        FrankingComplaintMissingFieldV1::FrankTagBase64Url => "frankTagBase64Url",
        FrankingComplaintMissingFieldV1::ServerFrankReceipt => "serverFrankReceipt",
    }
}

/// Result JSON of the review: the blocks (or `null`) next to the frozen verdict object.
fn franking_review_json(reviewed: &FrankingReviewResult) -> String {
    let verified = match &reviewed.verdict {
        FrankingReviewVerdict::Verified => serde_json::json!({ "ok": true }),
        FrankingReviewVerdict::CommitMismatch => {
            serde_json::json!({ "ok": false, "reason": "commit-mismatch" })
        }
        FrankingReviewVerdict::ReceiptSignatureInvalid => {
            serde_json::json!({ "ok": false, "reason": "receipt-signature-invalid" })
        }
        FrankingReviewVerdict::Unverifiable { missing } => serde_json::json!({
            "ok": false,
            "reason": "unverifiable",
            "missing": missing
                .iter()
                .map(|field| franking_missing_field_name(*field))
                .collect::<Vec<_>>(),
        }),
    };
    serde_json::json!({ "blocks": &reviewed.blocks, "verified": verified }).to_string()
}

/// Review one franking disclosure for this profile's own device.
///
/// The caller passes the frozen `GET .../disclosure` ciphertext and wraps, the
/// `GET .../server-key` `wrapTargets.ownItems` roster and the report scope. Rust loads the sealed
/// profile, matches its agreement key against the roster, unwraps the report content key and
/// reviews the disclosure, so no private key crosses the boundary.
///
/// The result is `{ "blocks": <blocks or null>, "verified": <verdict> }`, where the verdict is
/// `{ "ok": true }`, `{ "ok": false, "reason": "commit-mismatch" }`,
/// `{ "ok": false, "reason": "receipt-signature-invalid" }` or
/// `{ "ok": false, "reason": "unverifiable", "missing": [...] }`.
///
/// # Errors
///
/// Throws [`FscpFacadeErrorCode::FrankingNoDeviceWrap`] when the roster carries no entry for this
/// profile or no wrap matches its device, [`FscpFacadeErrorCode::InvalidFrankingInput`] for a
/// malformed or oversized params object or server key, [`FscpFacadeErrorCode::FrankingReviewFailed`]
/// when the own wrap or the disclosure does not open, [`FscpFacadeErrorCode::ProfileNotStored`],
/// [`FscpFacadeErrorCode::InvalidSessionState`] and the sealed-store codes.
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub async fn fscp_review_franking_disclosure(params_json: String) -> Result<String, JsValue> {
    review_franking_disclosure_params(&params_json)
        .await
        .map_err(js_error)
}

async fn review_franking_disclosure_params(raw: &str) -> Result<String, FscpFacadeErrorCode> {
    let input = parse_franking_review_input(raw)?;
    let owner_norm = owner_norm(&input.owner_user_uuid)?;
    let storage = open_store(&input.profile_id).await?;
    let material = load_material(&storage, &owner_norm).await?;
    let wraps: Vec<FrankingReviewWrapRef<'_>> = input
        .wraps
        .iter()
        .map(|row| FrankingReviewWrapRef {
            device_uuid: &row.device_uuid,
            wrapped_key: &row.wrapped_key,
        })
        .collect();
    let own_items: Vec<FrankingReviewOwnItem<'_>> = input
        .own_items
        .iter()
        .map(|row| FrankingReviewOwnItem {
            device_uuid: &row.device_uuid,
            agreement_public_key_base64_url: &row.agreement_public_key_base64_url,
        })
        .collect();
    let reviewed = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: &input.persisted_message_uuid,
            viewer_user_uuid: &input.viewer_user_uuid,
            disclosure_ciphertext: &input.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &input.server_franking_public_key_base64_url,
        },
    )
    .map_err(franking_review_code)?;
    Ok(franking_review_json(&reviewed))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use flora_client_fscp::FscpDeviceKeys;
    use flora_client_state::{
        Aead, AeadAdapter, EnvelopeHeader, StateError, StateKind, open as open_state,
        seal as seal_state,
    };
    use fscp_client::{
        FscpWireClock, build_fscp_wire_envelope, create_initial_fscp_identity,
        derive_agreement_public_key_bytes, local_material_from_profile_record,
        profile_record_from_local_material,
    };
    use fscp_crypto::CryptoError;
    use uuid::Uuid;

    const SENDER: &str = "11111111-1111-4111-8111-111111111111";
    const RECEIVER: &str = "22222222-2222-4222-8222-222222222222";
    const OTHER_SENDER: &str = "33333333-3333-4333-8333-333333333333";
    const MESSAGE: &str = "44444444-4444-4444-8444-444444444444";
    const MESSAGE_KEY: &str = "55555555-5555-4555-8555-555555555555";
    const CREATED_AT: &str = "2026-11-29T12:00:00.000Z";
    const OWNER: &str = SENDER;
    const PROFILE_ID: &str = "messaging.chat.flora-s.net.v1";
    const DH_PUBLIC: &str = "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIc";
    const SESSION_ID: &str = "66666666-6666-4666-8666-666666666666";

    /// Frozen v1 DM wire: this facade builder, counter RNG, the ids above and body "golden".
    const GOLDEN_V1_WIRE: &str = "fscp1:eyJ2ZXJzaW9uIjoxLCJtZXNzYWdlVXVpZCI6IjQ0NDQ0NDQ0LTQ0NDQtNDQ0NC04NDQ0LTQ0NDQ0NDQ0NDQ0NCIsImNvbnZlcnNhdGlvblV1aWQiOiI1MmFiZmYyYy0wMDY0LTU3NDAtODA2Mi1lNGQ3MmE3ZjZjNWYiLCJrZXlFcG9jaElkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIiwic2VuZGVyVXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJzZW5kZXJEZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwibWVzc2FnZUtleUlkIjoiNTU1NTU1NTUtNTU1NS00NTU1LTg1NTUtNTU1NTU1NTU1NTU1IiwiY3JlYXRlZEF0IjoiMjAyNi0xMS0yOVQxMjowMDowMC4wMDBaIiwiY2lwaGVydGV4dEJhc2U2NFVybCI6IldKY1BEVFRQbEJiR25FN3dlbmZaa04wRFRrNVk0WVItOG4wQTBabFo3UEtjWm1qZ3hhMDI0VVd1YldISlVBRExGNDFlX1YyLWhVQmZUMkRlUlRuWkduYUJHSkkxYTdVaDdNUVNGdk40d3VkLTBRcGtFREljalNvcTdlWmxOZlQ2LW1WclFfZE13cUNidkNiaWNQWE9BVVVFd0o5N3hHU0RMSnFHZmhPRXlfMVNISWR1TU5RV0ctaUlUZnBpMUJFcWxDcGxaTGpwSDN5YjVLVHU5RDVGbjhNQWQ3U3l3UzdMVjdvTTItWUoyQ1c5TmI0V2xMOVVJTjFmTGlyQmVJTlB5YXJ1ck1lRjdGREZlSlBSdlYzX2FMc1J5ODEzWGJkVVdZN0piQjR3N2tKWlVZQkNjOVJ2bFVNOGlPWEFIb3NUTVViN2ZSbXgwUG83bEROOWhMYlVMRS1LSTBzeDYyWmg0eWViNm5lZ3hFcyIsImFlYWQiOnsibmFtZSI6InhjaGFjaGEyMC1wb2x5MTMwNSIsIm5vbmNlQmFzZTY0VXJsIjoicGdzZEV4bGI1R2g5bHlBaUxPaGdvRkpLZEY0TkhGckwifSwicmVjaXBpZW50cyI6W3sidXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJJN0NNbWtlQlFUa2hNLTZGNGNwQjZtTGN6c2FmdFJGdG9IRTRBYlJiaEhVIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiI0NDYxODg0MC0zMWMzLTU0YWItOWRhMS1iMmYwMDFhYjEwZDAiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6ImJpQkJ3ZmdWQXlFR3JlNWNKY2d6a0F5d2R2ZGFwNWFhX0VXMXNLblNuLXciLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IkhwV3VVblN0QXlBVnBRVXh2ZUFYRVl6VkxyVEdvY1hzIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJFQXM5SWEtSFo3T1VlRkE2cTdkT2ZhZW5oY0llaEoydmg0dnNBcy1sRGd2SklUVlduNmhsdU5pOHN5NWRKNi1wIn19LHsidXNlclV1aWQiOiIyMjIyMjIyMi0yMjIyLTQyMjItODIyMi0yMjIyMjIyMjIyMjIiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJyOHZwSENZcUlGTTdtRzVxWVo5ejQ3aG5RdnVyMVFqM2dySmNScUFrY1RZIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiIzNmE1MzlmNy00NTA3LTVmYWMtOTZjNy1kODJhNmQ5OTY4MjYiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6InJ3TzlvVjFDV0FaajdCMWZ3SGFsWEVPNzgxZzIxeUVqTlBqdDNnTDlKamMiLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IjU2NEtIcUo4NEhvUkVhb2w5Nkh4UjFsVE9WcEl4RENyIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJBSFNOVno5eEctSVZsSVFpQ2stMUlYUF80ajkwb2d4XzQ4VGpBLXB4aGd1blVRck9lSUtSVTU4ZWlaLVV1empzIn19XSwic2VuZGVyU2lnbmluZ1B1YmxpY0tleUJhc2U2NFVybCI6Inp6Vkhmck55SEI4Ylp4Z1k2WDdmUDVya1dDeVllcVFBVjdIQ2pBUUNLeVEiLCJzZW5kZXJTaWduYXR1cmVCYXNlNjRVcmwiOiJpU0JtVUktTzNuUzNwYU1KR09CVURJYXBxeGRicXV0TWJKZ2VKTUlkQ25ocHcxMjd0ZkdFdkN5N2M4ZXBqaEVnNzQzVXctTEtsZGYxTnlpWWtoU1lCdyJ9";

    /// Deterministic byte source: the tests need distinct keys, not entropy.
    struct CounterRng(u64);

    impl SecureRandom for CounterRng {
        fn fill_bytes(&mut self, destination: &mut [u8]) -> Result<(), CryptoError> {
            for byte in destination {
                self.0 = self
                    .0
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *byte = (self.0 >> 33) as u8;
            }
            Ok(())
        }
    }

    fn material(seed: u64) -> FscpLocalMaterial {
        create_initial_fscp_identity(&mut CounterRng(seed)).expect("identity")
    }

    fn serialize(material: &FscpLocalMaterial) -> String {
        serde_json::to_string(&profile_record_from_local_material(material))
            .expect("serialized state")
    }

    fn dm_wire(sender: &FscpLocalMaterial, receiver: &FscpLocalMaterial, text: &str) -> String {
        build_fscp_wire_envelope(
            &mut CounterRng(7),
            &FscpWireClock {
                message_uuid: Uuid::parse_str(MESSAGE).expect("message uuid"),
                message_key_id: Uuid::parse_str(MESSAGE_KEY).expect("message key uuid"),
                created_at: CREATED_AT.to_owned(),
            },
            &BuildFscpWireEnvelopeParams {
                sender_user_uuid: Uuid::parse_str(SENDER).expect("sender uuid"),
                receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("receiver uuid"),
                sender_agreement_private_key: *sender.agreement_private_key(),
                sender_signing_private_key: sender.signing_private_key().to_vec(),
                receiver_agreement_public_key: derive_agreement_public_key_bytes(receiver),
                message_body: Some(text.to_owned()),
                message_payload: None,
                emit_frank_tag: false,
            },
        )
        .expect("wire")
    }

    fn inbound<'a>(
        wire: &'a str,
        expected_sender: &'a str,
        allow_unsigned_legacy: bool,
    ) -> InboundDm<'a> {
        InboundDm {
            wire,
            viewer_user_uuid: RECEIVER,
            expected_sender_user_uuid: expected_sender,
            expected_sender_device_uuid: None,
            allow_unsigned_legacy,
        }
    }

    fn replay_identity(sender_device: &str, message: &str, n: u32) -> String {
        format!(
            "{{\"senderDeviceUuid\":\"{sender_device}\",\"messageUuid\":\"{message}\",\
             \"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"{DH_PUBLIC}\",\
             \"ratchetN\":{n}}}"
        )
    }

    /// Hand-written executor: the crate is async-only through its ports (no async runtime).
    struct ThreadWaker(Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park(),
            }
        }
    }

    #[derive(Debug)]
    struct TestAeadError;

    impl fmt::Display for TestAeadError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("aead authentication failed")
        }
    }

    impl std::error::Error for TestAeadError {}

    /// Deterministic reversible AEAD double: XOR with the key plus an 8-byte tag over
    /// `aad || nonce || plaintext`. The envelope format, AAD and revision rule are the real ones.
    struct XorAead;

    #[derive(Clone)]
    struct TestKey(Vec<u8>);

    fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in aad.iter().chain(nonce).chain(body) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    impl AeadAdapter for XorAead {
        type Key = TestKey;
        type Error = TestAeadError;

        async fn seal(
            &self,
            key: &Self::Key,
            nonce: &[u8],
            aad: &[u8],
            plaintext: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            let mut out: Vec<u8> = plaintext
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
                .collect();
            out.extend_from_slice(&tag(aad, nonce, plaintext).to_be_bytes());
            Ok(out)
        }

        async fn open(
            &self,
            key: &Self::Key,
            nonce: &[u8],
            aad: &[u8],
            ciphertext: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            let (body, tag_bytes) =
                ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestAeadError)?);
            let plaintext: Vec<u8> = body
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
                .collect();
            if tag(aad, nonce, &plaintext).to_be_bytes() != tag_bytes {
                return Err(TestAeadError);
            }
            Ok(plaintext)
        }
    }

    /// Sealer that runs the real envelope format over the AEAD double and keeps the revision the
    /// way `WebFscpKeyStorage` does: read the stored envelope, authenticate it, bump, seal.
    struct RecordingSealer {
        key: TestKey,
        stored: RefCell<Option<ClientStateEnvelope>>,
        sealed_records: RefCell<Vec<FscpProfileRecord>>,
        foreign: bool,
    }

    impl RecordingSealer {
        fn new() -> Self {
            Self {
                key: TestKey(vec![0x5a, 0x11, 0x03, 0x77]),
                stored: RefCell::new(None),
                sealed_records: RefCell::new(Vec::new()),
                foreign: false,
            }
        }

        fn with_foreign_profile() -> Self {
            Self {
                foreign: true,
                ..Self::new()
            }
        }

        fn revision(&self) -> u64 {
            self.stored
                .borrow()
                .as_ref()
                .map_or(0, |envelope| envelope.revision)
        }
    }

    impl FscpStateSealer for RecordingSealer {
        async fn seal_profile(
            &mut self,
            owner_norm: &str,
            record: &FscpProfileRecord,
        ) -> Result<ClientStateEnvelope, FscpFacadeErrorCode> {
            if self.foreign {
                return Err(FscpFacadeErrorCode::ForeignSealedState);
            }
            let revision = self.revision().saturating_add(1);
            let nonce = [0x31_u8; 12];
            let plaintext = serde_json::to_vec(record)
                .map_err(|_| FscpFacadeErrorCode::SessionStateSerialization)?;
            let header = EnvelopeHeader {
                kind: StateKind::FscpProfile,
                revision,
                key_id: "fscp-profile-dek-v1",
                aead: Aead::Aes256Gcm,
                nonce: &nonce,
                account_id: owner_norm,
                profile_id: PROFILE_ID,
            };
            let envelope = seal_state(&XorAead, &self.key, &header, &plaintext)
                .await
                .map_err(|error| match error {
                    StateError::Adapter(_) => FscpFacadeErrorCode::SealedStateUnavailable,
                    StateError::Envelope(_) => FscpFacadeErrorCode::SessionStateSerialization,
                })?;
            self.sealed_records.borrow_mut().push(record.clone());
            *self.stored.borrow_mut() = Some(envelope.clone());
            Ok(envelope)
        }
    }

    fn open_sealed(
        key: &TestKey,
        envelope: &ClientStateEnvelope,
        owner_norm: &str,
    ) -> Result<Vec<u8>, FscpFacadeErrorCode> {
        block_on(open_state(
            &XorAead,
            key,
            StateKind::FscpProfile,
            envelope,
            owner_norm,
            PROFILE_ID,
        ))
        .map_err(|error| match error {
            StateError::Adapter(_) => FscpFacadeErrorCode::ForeignSealedState,
            StateError::Envelope(_) => FscpFacadeErrorCode::SealedStateUnavailable,
        })
    }

    #[test]
    fn abi_version_is_pinned() {
        assert_eq!(fscp_abi_version(), FSCP_FACADE_ABI_VERSION);
        assert_eq!(fscp_abi_version(), 6);
    }

    #[test]
    fn error_codes_are_frozen_one_through_twenty_two() {
        let frozen = [
            (FscpFacadeErrorCode::InvalidSessionState, 1),
            (FscpFacadeErrorCode::SessionStateSerialization, 2),
            (FscpFacadeErrorCode::NotFscpWire, 3),
            (FscpFacadeErrorCode::MalformedEnvelope, 4),
            (FscpFacadeErrorCode::SignatureMissing, 5),
            (FscpFacadeErrorCode::SignatureInvalid, 6),
            (FscpFacadeErrorCode::NoRecipientEntry, 7),
            (FscpFacadeErrorCode::RkeUnwrapFailed, 8),
            (FscpFacadeErrorCode::BodyDecryptFailed, 9),
            (FscpFacadeErrorCode::MalformedPlaintext, 10),
            (FscpFacadeErrorCode::SenderMismatch, 11),
            (FscpFacadeErrorCode::InvalidSafetyNumberInput, 12),
            (FscpFacadeErrorCode::InvalidEnvelopeInput, 13),
            (FscpFacadeErrorCode::SigningKeyUnavailable, 14),
            (FscpFacadeErrorCode::EnvelopeBuildFailed, 15),
            (FscpFacadeErrorCode::SealedStateUnavailable, 16),
            (FscpFacadeErrorCode::ForeignSealedState, 17),
            (FscpFacadeErrorCode::ReplayStoreRequired, 18),
            (FscpFacadeErrorCode::ReplayIdentityConflict, 19),
            (FscpFacadeErrorCode::InvalidReplayIdentity, 20),
            (FscpFacadeErrorCode::InvalidOwner, 21),
            (FscpFacadeErrorCode::InvalidSafetyNumberV2Input, 22),
        ];
        for (variant, code) in frozen {
            assert_eq!(variant.code(), code, "{variant:?}");
        }
    }

    #[test]
    fn transport_free_error_codes_are_frozen_twenty_three_through_thirty_two() {
        let frozen = [
            (FscpFacadeErrorCode::ProfileNotStored, 23),
            (FscpFacadeErrorCode::InvalidBackupPayload, 24),
            (FscpFacadeErrorCode::BackupAuthFailed, 25),
            (FscpFacadeErrorCode::BackupMalformed, 26),
            (FscpFacadeErrorCode::BackupKdfFailed, 27),
            (FscpFacadeErrorCode::BackupBuildFailed, 28),
            (FscpFacadeErrorCode::RandomUnavailable, 29),
            (FscpFacadeErrorCode::InvalidBuildInput, 30),
            (FscpFacadeErrorCode::InvalidParams, 31),
            (FscpFacadeErrorCode::BackupOwnerMismatch, 32),
        ];
        for (variant, code) in frozen {
            assert_eq!(variant.code(), code, "{variant:?}");
        }
        // The table stays contiguous: codes 1..=22 are pinned by the test above, and a new entry
        // must extend the run instead of reusing a number.
        assert_eq!(FscpFacadeErrorCode::BackupOwnerMismatch.code(), 32);
    }

    #[test]
    fn the_transport_seam_codes_are_frozen_thirty_three_through_thirty_five() {
        assert_eq!(FscpFacadeErrorCode::TransportNotConfigured.code(), 33);
        assert_eq!(FscpFacadeErrorCode::TransportResponseInvalid.code(), 34);
        assert_eq!(FscpFacadeErrorCode::OrchestrationFailed.code(), 35);
    }

    #[test]
    fn the_franking_review_codes_are_frozen_thirty_six_through_thirty_eight() {
        assert_eq!(FscpFacadeErrorCode::FrankingNoDeviceWrap.code(), 36);
        assert_eq!(FscpFacadeErrorCode::InvalidFrankingInput.code(), 37);
        assert_eq!(FscpFacadeErrorCode::FrankingReviewFailed.code(), 38);
    }

    #[test]
    fn the_franking_review_json_is_frozen() {
        let blocks = Some(vec![fscp_client::FscpMessageBlock::Text {
            body: "показать ревьюеру".to_string(),
        }]);
        let verified = franking_review_json(&FrankingReviewResult {
            blocks: blocks.clone(),
            verdict: FrankingReviewVerdict::Verified,
        });
        assert_eq!(
            verified,
            serde_json::json!({
                "blocks": [{"kind": "text", "body": "показать ревьюеру"}],
                "verified": {"ok": true},
            })
            .to_string()
        );

        let mismatch = franking_review_json(&FrankingReviewResult {
            blocks: None,
            verdict: FrankingReviewVerdict::CommitMismatch,
        });
        assert_eq!(
            mismatch,
            serde_json::json!({
                "blocks": null,
                "verified": {"ok": false, "reason": "commit-mismatch"},
            })
            .to_string()
        );

        let receipt = franking_review_json(&FrankingReviewResult {
            blocks: None,
            verdict: FrankingReviewVerdict::ReceiptSignatureInvalid,
        });
        assert_eq!(
            receipt,
            serde_json::json!({
                "blocks": null,
                "verified": {"ok": false, "reason": "receipt-signature-invalid"},
            })
            .to_string()
        );

        let unverifiable = franking_review_json(&FrankingReviewResult {
            blocks: None,
            verdict: FrankingReviewVerdict::Unverifiable {
                missing: vec![FrankingComplaintMissingFieldV1::ServerFrankReceipt],
            },
        });
        assert_eq!(
            unverifiable,
            serde_json::json!({
                "blocks": null,
                "verified": {
                    "ok": false,
                    "reason": "unverifiable",
                    "missing": ["serverFrankReceipt"],
                },
            })
            .to_string()
        );
    }

    #[test]
    fn the_franking_review_input_parser_is_strict() {
        let valid = format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"persistedMessageUuid\":\"{MESSAGE}\",\"viewerUserUuid\":\"{RECEIVER}\",\
             \"disclosureCiphertext\":\"sealed\",\"wraps\":[],\"ownItems\":[],\
             \"serverFrankingPublicKeyBase64Url\":\"key\"}}"
        );
        let input = parse_franking_review_input(&valid).expect("valid input");
        assert_eq!(input.persisted_message_uuid, MESSAGE);
        assert!(input.wraps.is_empty());

        let malformed = [
            String::new(),
            "[]".to_string(),
            // Unknown field.
            format!("{},\"extra\":1}}", &valid[..valid.len() - 1]),
            // Missing `ownItems`.
            valid.replace(",\"ownItems\":[]", ""),
            // A wrap row without `wrappedKey`.
            valid.replace("\"wraps\":[]", "\"wraps\":[{\"deviceUuid\":\"d\"}]"),
            // An own item that is not an object.
            valid.replace("\"ownItems\":[]", "\"ownItems\":[1]"),
        ];
        for raw in malformed {
            assert_eq!(
                parse_franking_review_input(&raw).err(),
                Some(FscpFacadeErrorCode::InvalidFrankingInput),
                "{raw}"
            );
        }
    }

    #[test]
    fn the_franking_review_input_parser_caps_rows_and_strings() {
        let valid = format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"persistedMessageUuid\":\"{MESSAGE}\",\"viewerUserUuid\":\"{RECEIVER}\",\
             \"disclosureCiphertext\":\"sealed\",\"wraps\":[],\"ownItems\":[],\
             \"serverFrankingPublicKeyBase64Url\":\"key\"}}"
        );
        let long_uuid = "a".repeat(FSCP_FRANKING_MAX_UUID_CHARS + 1);
        let long_public_key = "A".repeat(FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS + 1);
        let long_wrap = "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS + 1);
        let long_disclosure = "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS + 1);
        let wrap_row = "{\"deviceUuid\":\"d\",\"wrappedKey\":\"wk\"}";
        let too_many_wraps = vec![wrap_row; FSCP_FRANKING_MAX_WRAP_ROWS + 1].join(",");
        let own_row = "{\"deviceUuid\":\"d\",\"agreementPublicKeyBase64Url\":\"pk\"}";
        let too_many_own_items = vec![own_row; FSCP_FRANKING_MAX_OWN_ITEM_ROWS + 1].join(",");
        let oversized = [
            valid.replace("\"sealed\"", &format!("\"{long_disclosure}\"")),
            valid.replace(
                "\"wraps\":[]",
                &format!(
                    "\"wraps\":[{{\"deviceUuid\":\"{long_uuid}\",\"wrappedKey\":\"wk\"}}]"
                ),
            ),
            valid.replace(
                "\"wraps\":[]",
                &format!(
                    "\"wraps\":[{{\"deviceUuid\":\"d\",\"wrappedKey\":\"{long_wrap}\"}}]"
                ),
            ),
            valid.replace("\"wraps\":[]", &format!("\"wraps\":[{too_many_wraps}]")),
            valid.replace(
                "\"ownItems\":[]",
                &format!(
                    "\"ownItems\":[{{\"deviceUuid\":\"{long_uuid}\",\"agreementPublicKeyBase64Url\":\"pk\"}}]"
                ),
            ),
            valid.replace(
                "\"ownItems\":[]",
                &format!(
                    "\"ownItems\":[{{\"deviceUuid\":\"d\",\"agreementPublicKeyBase64Url\":\"{long_public_key}\"}}]"
                ),
            ),
            valid.replace("\"ownItems\":[]", &format!("\"ownItems\":[{too_many_own_items}]")),
            valid.replace(&format!("\"{SENDER}\""), &format!("\"{long_uuid}\"")),
            valid.replace(&format!("\"{MESSAGE}\""), &format!("\"{long_uuid}\"")),
            valid.replace(&format!("\"{RECEIVER}\""), &format!("\"{long_uuid}\"")),
            valid.replace(PROFILE_ID, &"p".repeat(FRANKING_PROFILE_ID_MAX_CHARS + 1)),
            valid.replace("\"key\"", &format!("\"{long_public_key}\"")),
        ];
        for raw in oversized {
            assert_eq!(
                parse_franking_review_input(&raw).err(),
                Some(FscpFacadeErrorCode::InvalidFrankingInput),
                "the oversized input must map to InvalidFrankingInput"
            );
        }

        let boundary = valid.replace(
            "\"wraps\":[]",
            &format!(
                "\"wraps\":[{}]",
                vec![wrap_row; FSCP_FRANKING_MAX_WRAP_ROWS].join(",")
            ),
        );
        let input = parse_franking_review_input(&boundary).expect("the row cap itself is accepted");
        assert_eq!(input.wraps.len(), FSCP_FRANKING_MAX_WRAP_ROWS);

        let max_input = format!(
            "{{\"ownerUserUuid\":\"{}\",\"profileId\":\"{}\",\
             \"persistedMessageUuid\":\"{}\",\"viewerUserUuid\":\"{}\",\
             \"disclosureCiphertext\":\"{}\",
             \"wraps\":[{{\"deviceUuid\":\"{}\",\"wrappedKey\":\"{}\"}}],
             \"ownItems\":[{{\"deviceUuid\":\"{}\",\"agreementPublicKeyBase64Url\":\"{}\"}}],
             \"serverFrankingPublicKeyBase64Url\":\"{}\"}}",
            "o".repeat(FSCP_FRANKING_MAX_UUID_CHARS),
            "p".repeat(FRANKING_PROFILE_ID_MAX_CHARS),
            "u".repeat(FSCP_FRANKING_MAX_UUID_CHARS),
            "v".repeat(FSCP_FRANKING_MAX_UUID_CHARS),
            "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS),
            "d".repeat(FSCP_FRANKING_MAX_UUID_CHARS),
            "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS),
            "e".repeat(FSCP_FRANKING_MAX_UUID_CHARS),
            "A".repeat(FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS),
            "A".repeat(FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS),
        );
        let input = parse_franking_review_input(&max_input).expect("max-size fields are accepted");
        assert_eq!(
            input.disclosure_ciphertext.len(),
            FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS
        );
        assert_eq!(input.wraps.len(), 1);
        assert_eq!(input.own_items.len(), 1);
    }

    #[test]
    fn franking_input_too_large_maps_to_invalid_franking_input() {
        assert_eq!(
            franking_review_code(FrankingReviewError::InputTooLarge),
            FscpFacadeErrorCode::InvalidFrankingInput
        );
    }

    #[test]
    fn storage_failures_map_onto_two_codes() {
        assert_eq!(
            storage_code(&WebFscpStorageError::Unreadable),
            FscpFacadeErrorCode::ForeignSealedState
        );
        assert_eq!(
            storage_code(&WebFscpStorageError::Corrupt),
            FscpFacadeErrorCode::ForeignSealedState
        );
        assert_eq!(
            storage_code(&WebFscpStorageError::Platform(
                super::super::state_db::StateDbError::Unavailable
            )),
            FscpFacadeErrorCode::SealedStateUnavailable
        );
    }

    #[test]
    fn session_state_import_is_opaque_and_redacted() {
        let receiver = material(21);
        let imported = fscp_import_session_state(&serialize(&receiver)).expect("imported state");

        assert_eq!(format!("{imported:?}"), "FscpSessionState(<redacted>)");
    }

    #[test]
    fn import_rejects_non_profile_blobs() {
        for blob in ["", "{}", "not json", "[1,2,3]"] {
            assert!(
                matches!(
                    FscpSessionState::parse(blob),
                    Err(FscpFacadeErrorCode::InvalidSessionState)
                ),
                "{blob:?}"
            );
        }
    }

    #[test]
    fn a_built_dm_opens_for_the_addressed_viewer() {
        let sender = material(31);
        let receiver = material(32);
        let wire = dm_wire(&sender, &receiver, "hello facade");

        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let plaintext_json = state
            .open(&wire, RECEIVER, SENDER, None, false)
            .expect("opened");
        let plaintext: serde_json::Value =
            serde_json::from_str(&plaintext_json).expect("plaintext json");

        assert_eq!(plaintext["type"], "blocks");
        assert_eq!(plaintext["version"], 1);
        assert_eq!(plaintext["blocks"][0]["kind"], "text");
        assert_eq!(plaintext["blocks"][0]["body"], "hello facade");
    }

    #[test]
    fn the_one_shot_entry_matches_the_handle_entry() {
        let sender = material(41);
        let receiver = material(42);
        let wire = dm_wire(&sender, &receiver, "one shot");
        let state_json = serialize(&receiver);

        let handle = fscp_import_session_state(&state_json).expect("state");
        let from_handle = handle
            .open(&wire, RECEIVER, SENDER, None, false)
            .expect("handle");
        let one_shot = fscp_open_dm_envelope(&wire, &state_json, RECEIVER, SENDER, None, false)
            .expect("one shot");

        assert_eq!(from_handle, one_shot);
    }

    #[test]
    fn a_foreign_viewer_gets_no_recipient_entry() {
        let sender = material(51);
        let receiver = material(52);
        let wire = dm_wire(&sender, &receiver, "private");
        let state = FscpSessionState::parse(&serialize(&material(53))).expect("state");

        let wrong_viewer = InboundDm {
            wire: &wire,
            viewer_user_uuid: OTHER_SENDER,
            expected_sender_user_uuid: SENDER,
            expected_sender_device_uuid: None,
            allow_unsigned_legacy: false,
        };
        assert_eq!(
            open_dm(&state.material, &wrong_viewer),
            Err(FscpFacadeErrorCode::NoRecipientEntry)
        );
    }

    #[test]
    fn a_mismatched_sender_fails_closed() {
        let sender = material(61);
        let receiver = material(62);
        let wire = dm_wire(&sender, &receiver, "who sent this");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");

        assert_eq!(
            open_dm(&state.material, &inbound(&wire, OTHER_SENDER, false)),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
        let pinned_device = InboundDm {
            wire: &wire,
            viewer_user_uuid: RECEIVER,
            expected_sender_user_uuid: SENDER,
            expected_sender_device_uuid: Some(OTHER_SENDER),
            allow_unsigned_legacy: false,
        };
        assert_eq!(
            open_dm(&state.material, &pinned_device),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
        let missing_device = InboundDm {
            wire: &wire,
            viewer_user_uuid: RECEIVER,
            expected_sender_user_uuid: SENDER,
            expected_sender_device_uuid: Some("77777777-7777-4777-8777-777777777777"),
            allow_unsigned_legacy: false,
        };
        assert_eq!(
            open_dm(&state.material, &missing_device),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
    }

    #[test]
    fn a_tampered_wire_maps_onto_a_stable_code() {
        let sender = material(71);
        let receiver = material(72);
        let wire = dm_wire(&sender, &receiver, "tamper me");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");

        assert_eq!(
            open_dm(&state.material, &inbound("not-fscp", SENDER, false)),
            Err(FscpFacadeErrorCode::NotFscpWire)
        );

        let mut bytes = wire.into_bytes();
        let last = bytes.len() - 2;
        bytes[last] = if bytes[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).expect("utf8");
        let code = open_dm(&state.material, &inbound(&tampered, SENDER, false))
            .expect_err("tampered wire must fail");
        assert!(matches!(
            code,
            FscpFacadeErrorCode::MalformedEnvelope
                | FscpFacadeErrorCode::SignatureInvalid
                | FscpFacadeErrorCode::BodyDecryptFailed
        ));
    }

    #[test]
    fn safety_number_matches_the_frozen_vector() {
        // `documents/test-vectors/fingerprint-v1.json`.
        let hex = fscp_safety_number(
            "22222222-2222-4222-8222-222222222222",
            "11111111-1111-4111-8111-111111111111",
            "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIc",
            "Xkz0a9llBN1A_36RPfjzO9Y_D58GCXIDDLtFpQRxafQ",
        )
        .expect("safety number");

        assert_eq!(
            hex,
            "00677d9844b995897e50b1fa7e2e1c20fdfa27eb6a387b566d12d5e8ac91fd26"
        );
        assert_eq!(
            safety_number_hex(
                "22222222-2222-4222-8222-222222222222",
                "11111111-1111-4111-8111-111111111111",
                "Xkz0a9llBN1A_36RPfjzO9Y_D58GCXIDDLtFpQRxafQ",
                "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIc",
            )
            .expect("order independent"),
            hex
        );
    }

    #[test]
    fn safety_number_rejects_bad_keys() {
        for key in [
            "",
            "AAAA",
            "not base64url!",
            "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIcAA",
        ] {
            assert_eq!(
                safety_number_hex(
                    "22222222-2222-4222-8222-222222222222",
                    "11111111-1111-4111-8111-111111111111",
                    key,
                    "Xkz0a9llBN1A_36RPfjzO9Y_D58GCXIDDLtFpQRxafQ",
                ),
                Err(FscpFacadeErrorCode::InvalidSafetyNumberInput),
                "{key:?}"
            );
        }
    }

    /// Harness golden of the v2 safety number: both identity pairs, the preimage and the
    /// negative preimages (`tools/fscp_harness/goldens/safety_number_v2.json`).
    #[cfg(feature = "fcs2")]
    fn safety_number_v2_golden() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../../../../../../tools/fscp_harness/goldens/safety_number_v2.json"
        ))
        .expect("safety number v2 golden")
    }

    /// One golden identity as the nine facade arguments expect it.
    #[cfg(feature = "fcs2")]
    fn golden_identity(identity: &serde_json::Value) -> [String; 4] {
        [
            identity["userUuid"].as_str().expect("userUuid").to_owned(),
            identity["keyEpochId"]
                .as_str()
                .expect("keyEpochId")
                .to_owned(),
            identity["ed25519PublicKey"]
                .as_str()
                .expect("ed25519PublicKey")
                .to_owned(),
            identity["mlDsa65PublicKey"]
                .as_str()
                .expect("mlDsa65PublicKey")
                .to_owned(),
        ]
    }

    /// Call the facade entry from a conversation id and two `[user, epoch, ed25519, ml-dsa]`
    /// tuples, which is exactly the wasm argument order.
    #[cfg(feature = "fcs2")]
    fn safety_number_v2_entry(
        conversation: &str,
        first: &[String; 4],
        second: &[String; 4],
    ) -> String {
        fscp_safety_number_v2(
            conversation,
            &first[0],
            &first[1],
            &first[2],
            &first[3],
            &second[0],
            &second[1],
            &second[2],
            &second[3],
        )
        .expect("safety number v2")
    }

    #[cfg(feature = "fcs2")]
    #[test]
    fn safety_number_v2_matches_the_harness_golden() {
        let golden = safety_number_v2_golden();
        let inputs = &golden["inputs"];
        let identities = inputs["identities"].as_array().expect("identities");
        let first = golden_identity(&identities[0]);
        let second = golden_identity(&identities[1]);
        let conversation = inputs["conversationUuid"]
            .as_str()
            .expect("conversationUuid");

        let hex = safety_number_v2_entry(conversation, &first, &second);

        assert_eq!(hex, golden["safetyNumber"].as_str().expect("safetyNumber"));
        assert_eq!(hex.len(), fscp_client::v2::SAFETY_NUMBER_HEX_CHARS_V2);
        assert_eq!(hex.len(), 128);
        assert!(
            hex.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "{hex}"
        );

        // The kernel's preimage is the §9 line: domain, conversation, then both pairs in key
        // order. The facade must not add, drop or reorder a field on the way across the boundary.
        let value = safety_number_v2_value(
            conversation,
            &first[0],
            &first[1],
            &first[2],
            &first[3],
            &second[0],
            &second[1],
            &second[2],
            &second[3],
        )
        .expect("safety number value");
        assert_eq!(
            value.preimage(),
            golden["preimage"].as_str().expect("preimage")
        );
        assert!(value.preimage().starts_with("flora.fscp.v2.safety-number|"));
        assert_eq!(value.preimage().split('|').count(), 10);
        assert_eq!(value.as_str(), hex);
    }

    #[cfg(feature = "fcs2")]
    #[test]
    fn safety_number_v2_is_independent_of_participant_order_and_epochs() {
        let golden = safety_number_v2_golden();
        let inputs = &golden["inputs"];
        let identities = inputs["identities"].as_array().expect("identities");
        let first = golden_identity(&identities[0]);
        let second = golden_identity(&identities[1]);
        let conversation = inputs["conversationUuid"]
            .as_str()
            .expect("conversationUuid");

        let forward = safety_number_v2_entry(conversation, &first, &second);
        let reversed = safety_number_v2_entry(conversation, &second, &first);

        assert_eq!(reversed, forward);
        assert_eq!(
            reversed,
            golden["reversed"]["safetyNumber"]
                .as_str()
                .expect("reversed safety number")
        );
        // Two different epochs: each side keeps its own `keyEpochId` and both still agree.
        assert_ne!(first[1], second[1]);
    }

    #[cfg(feature = "fcs2")]
    #[test]
    fn safety_number_v2_binds_both_identity_pairs() {
        let golden = safety_number_v2_golden();
        let inputs = &golden["inputs"];
        let identities = inputs["identities"].as_array().expect("identities");
        let conversation = inputs["conversationUuid"]
            .as_str()
            .expect("conversationUuid");
        let positive = safety_number_v2_entry(
            conversation,
            &golden_identity(&identities[0]),
            &golden_identity(&identities[1]),
        );

        // Negative 1: one epoch for both participants. The Epoch travels with its own keys, and
        // the golden pins the resulting number, so an epoch-only change is visible.
        let one_epoch = &golden["negatives"]["oneEpochForBoth"]["identities"];
        let one_epoch = one_epoch.as_array().expect("one-epoch identities");
        let one_epoch_hex = safety_number_v2_entry(
            conversation,
            &golden_identity(&one_epoch[0]),
            &golden_identity(&one_epoch[1]),
        );
        assert_eq!(
            one_epoch_hex,
            golden["negatives"]["oneEpochForBoth"]["safetyNumber"]
                .as_str()
                .expect("one-epoch safety number")
        );
        assert_ne!(one_epoch_hex, positive);

        // Negative 2: keys swapped across identities. Both identity pairs are in the number, so
        // moving an ML-DSA-65 half alone already changes it.
        let swapped = &golden["negatives"]["keysSwappedAcrossIdentities"]["identities"];
        let swapped = swapped.as_array().expect("swapped identities");
        let swapped_hex = safety_number_v2_entry(
            conversation,
            &golden_identity(&swapped[0]),
            &golden_identity(&swapped[1]),
        );
        assert_eq!(
            swapped_hex,
            golden["negatives"]["keysSwappedAcrossIdentities"]["safetyNumber"]
                .as_str()
                .expect("swapped safety number")
        );
        assert_ne!(swapped_hex, positive);

        // Negative 3: an ML-DSA-65 half alone (the Ed25519 halves stay apart) must not collide
        // with the positive value.
        let mut ml_dsa_changed = golden_identity(&identities[1]);
        ml_dsa_changed[3] = golden_identity(&identities[0])[3].clone();
        let ml_dsa_hex = safety_number_v2_entry(
            conversation,
            &golden_identity(&identities[0]),
            &ml_dsa_changed,
        );
        assert_ne!(ml_dsa_hex, positive);
    }

    #[cfg(feature = "fcs2")]
    #[test]
    fn safety_number_v2_rejects_malformed_identities() {
        let golden = safety_number_v2_golden();
        let identities = golden["inputs"]["identities"]
            .as_array()
            .expect("identities");
        let first = golden_identity(&identities[0]);
        let second = golden_identity(&identities[1]);
        let conversation = golden["inputs"]["conversationUuid"]
            .as_str()
            .expect("conversationUuid")
            .to_owned();

        let broken = [
            // Not a UUID.
            ("conversation", "not-a-uuid".to_owned(), 0, 0),
            ("user", "nope".to_owned(), 0, 0),
            ("epoch", "nope".to_owned(), 0, 1),
            // Not base64url.
            ("ed25519", "not base64url!".to_owned(), 0, 2),
            ("ml-dsa base64", "%%%".to_owned(), 0, 3),
            // Wrong lengths: the kernel checks the ML-DSA-65 key, the facade the Ed25519 key.
            ("ed25519 length", "AAAA".to_owned(), 1, 2),
            ("ml-dsa length", "AAAA".to_owned(), 1, 3),
        ];
        for (label, value, identity_index, field) in broken {
            let mut pair = [first.clone(), second.clone()];
            let conversation_candidate = if label == "conversation" {
                value.clone()
            } else {
                conversation.clone()
            };
            pair[identity_index][field] = value;
            let result = safety_number_v2_value(
                &conversation_candidate,
                &pair[0][0],
                &pair[0][1],
                &pair[0][2],
                &pair[0][3],
                &pair[1][0],
                &pair[1][1],
                &pair[1][2],
                &pair[1][3],
            );
            assert_eq!(
                result.err(),
                Some(FscpFacadeErrorCode::InvalidSafetyNumberV2Input),
                "{label}"
            );
        }

        // Identical signing keys make the ordering ambiguous.
        let identical = safety_number_v2_value(
            &conversation,
            &first[0],
            &first[1],
            &first[2],
            &first[3],
            &first[0],
            &first[1],
            &first[2],
            &first[3],
        );
        assert_eq!(
            identical.err(),
            Some(FscpFacadeErrorCode::InvalidSafetyNumberV2Input)
        );
    }

    #[cfg(feature = "fcs2")]
    #[test]
    fn safety_number_v2_verification_resets_on_a_changed_number() {
        let golden = safety_number_v2_golden();
        let current = golden["safetyNumber"].as_str().expect("safetyNumber");
        let changed = golden["negatives"]["oneEpochForBoth"]["safetyNumber"]
            .as_str()
            .expect("negative");

        assert_eq!(
            safety_number_v2_verification(current, current),
            SafetyNumberVerificationV2::Verified
        );
        assert_eq!(
            safety_number_v2_verification(&format!(" {current}\n"), current),
            SafetyNumberVerificationV2::Verified
        );
        assert_eq!(
            safety_number_v2_verification(current, changed),
            SafetyNumberVerificationV2::KeyChanged
        );
        assert_eq!(
            safety_number_v2_verification(current, &current[..127]),
            SafetyNumberVerificationV2::KeyChanged
        );
    }

    /// Production half of this module (everything above the test module).
    ///
    /// The web-surface invariants are read from the source itself: no plaintext key store, no
    /// preview key, and an export list that cannot quietly grow a state or key getter.
    fn production_source() -> &'static str {
        include_str!("fscp_facade.rs")
            .split("\n#[cfg(test)]")
            .next()
            .expect("production source")
    }

    /// Production source without its comment lines, so a doc sentence that names a banned sink
    /// does not count as a use of it.
    fn production_code() -> String {
        production_source()
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_module_has_no_plaintext_key_storage_and_no_preview_surface() {
        let source = production_source();
        // Guard the split: the test module must not be part of the scanned text.
        assert!(!source.contains("safety_number_v2_golden"));
        let code = production_code();
        for token in [
            "localStorage",
            "local_storage",
            "sessionStorage",
            "session_storage",
            "previewKey",
            "preview_key",
            "fscpnp2:",
        ] {
            assert!(
                !code.contains(token),
                "the facade code must not carry {token}"
            );
        }
    }

    #[test]
    fn the_wasm_exports_are_the_expected_set() {
        let code = production_code();
        // Both entry shapes are scanned: a transport-free entry is `async` because it awaits the
        // sealed store, so matching only `pub fn` would let an unlisted export slip through.
        let mut actual: Vec<&str> = Vec::new();
        for prefix in ["pub fn ", "pub async fn "] {
            for (at, _) in code.match_indices(prefix) {
                let rest = &code[at + prefix.len()..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .expect("fn name end");
                if rest[..end].starts_with("fscp_") {
                    actual.push(&rest[..end]);
                }
            }
        }
        actual.sort_unstable();
        // The source set is feature-independent; the `fcs2` entry must carry its gate, which the
        // window check below proves for the profile that does not compile it.
        let mut expected = vec![
            "fscp_abi_version",
            "fscp_bootstrap_key_backup_plaintext",
            "fscp_build_dm_envelope",
            "fscp_build_group_envelope",
            "fscp_build_organizer_envelope",
            "fscp_check_epoch",
            "fscp_create_key_backup",
            "fscp_create_recovery_backup",
            "fscp_dm_conversation_uuid",
            "fscp_ensure_key_backup",
            "fscp_import_session_state",
            "fscp_is_dm_wire",
            "fscp_is_group_wire",
            "fscp_is_organizer_wire",
            "fscp_open_dm_envelope",
            "fscp_open_dm_envelope_unpinned",
            "fscp_open_group_envelope",
            "fscp_open_organizer_envelope",
            "fscp_plaintext_preview",
            "fscp_profile_clear",
            "fscp_profile_clear_all",
            "fscp_profile_load",
            "fscp_profile_persist",
            "fscp_recovery_phrase_generate",
            "fscp_recovery_phrase_normalize",
            "fscp_recovery_phrase_validate",
            "fscp_replay_gate_new",
            "fscp_resolve_material",
            "fscp_restore_key_backup",
            "fscp_restore_recovery_backup",
            "fscp_review_franking_disclosure",
            "fscp_safety_number",
            "fscp_safety_number_v2",
            "fscp_sync_on_login",
            "fscp_transport_set",
        ];
        expected.sort_unstable();
        assert_eq!(actual, expected);

        let at = code
            .find("pub fn fscp_safety_number_v2")
            .expect("the v2 export is part of the source");
        let gate_window = code[..at]
            .rsplit('\n')
            .take(12)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            gate_window.contains("#[cfg(feature = \"fcs2\")]"),
            "the v2 export must stay behind the fcs2 feature"
        );

        // A name in the source is not an ABI: every export must carry the wasm-bindgen attribute
        // in the attribute block immediately above it, or the JS artifact silently lacks it. Three
        // lines cover the attribute, an optional `#[must_use]` and the `fcs2` gate; a longer window
        // would accept the attribute of a neighbouring export.
        for name in &expected {
            let needle = format!("fn {name}(");
            let at = code
                .find(&needle)
                .unwrap_or_else(|| panic!("missing {name}"));
            let window = code[..at]
                .rsplit('\n')
                .take(3)
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                window.contains("wasm_bindgen"),
                "{name} must be exported to JS"
            );
        }
    }

    /// Web devices publish `previewKey: null` (`fscp_v2.md` §14, D28/D39) and receive a generic
    /// push; the harness golden is the wire form, not a vector this crate invents.
    #[cfg(feature = "fcs2")]
    #[test]
    fn a_web_device_bundle_publishes_a_null_preview_key() {
        let golden: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../tools/fscp_harness/goldens/device_bundle_v2.json"
        ))
        .expect("device bundle v2 golden");

        for section in ["publishedActiveBundle", "envelopeCopyBundle"] {
            let bundle = &golden[section];
            assert!(bundle.is_object(), "{section}");
            assert!(
                bundle.get("previewKey").is_some(),
                "{section} must carry the previewKey field"
            );
            assert_eq!(bundle["previewKey"], serde_json::Value::Null, "{section}");
        }
        assert_eq!(golden["verification"]["previewKey"], "null");
        // The envelope copy never carries a pre-key pool either; the pool stays server-side.
        assert_eq!(
            golden["envelopeCopyBundle"]["oneTimePreKeys"]
                .as_array()
                .expect("oneTimePreKeys")
                .len(),
            0
        );
    }

    #[test]
    fn build_errors_map_onto_frozen_codes() {
        assert_eq!(
            build_code(&EnvelopeBuildError::SigningKeyTooShort),
            FscpFacadeErrorCode::SigningKeyUnavailable
        );
        assert_eq!(
            build_code(&EnvelopeBuildError::Serialize(
                serde_json::from_str::<serde_json::Value>("not json").expect_err("invalid json")
            )),
            FscpFacadeErrorCode::EnvelopeBuildFailed
        );
    }

    #[test]
    fn the_builder_produces_the_frozen_v1_wire() {
        let sender = material(91);
        let receiver = material(92);
        let receiver_key = base64url::encode(&derive_agreement_public_key_bytes(&receiver));
        let input = DmEnvelopeInput {
            sender_user_uuid: SENDER,
            receiver_user_uuid: RECEIVER,
            receiver_agreement_public_key_base64_url: &receiver_key,
            body: Some("golden"),
            payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };

        let first = build_dm_wire(&mut CounterRng(7), &sender, &input).expect("wire");
        let second = build_dm_wire(&mut CounterRng(7), &sender, &input).expect("wire");

        assert_eq!(first, second, "the same inputs and entropy must repeat");
        assert!(first.starts_with("fscp1:"), "v1 wire prefix");
        assert_eq!(first.len(), 3002, "the padded v1 wire is byte-stable");
        // Provenance: produced by this builder with the counter RNG above. A change in the frozen
        // v1 bytes fails here as well as in the kernel vectors.
        assert_eq!(first, GOLDEN_V1_WIRE);
    }

    #[test]
    fn a_built_wire_opens_through_the_facade() {
        let sender = material(93);
        let receiver = material(94);
        let receiver_key = base64url::encode(&derive_agreement_public_key_bytes(&receiver));
        let wire = build_dm_wire(
            &mut CounterRng(7),
            &sender,
            &DmEnvelopeInput {
                sender_user_uuid: SENDER,
                receiver_user_uuid: RECEIVER,
                receiver_agreement_public_key_base64_url: &receiver_key,
                body: Some("sent by the facade"),
                payload: None,
                message_uuid: MESSAGE,
                message_key_id: MESSAGE_KEY,
                created_at: CREATED_AT,
            },
        )
        .expect("wire");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");

        let plaintext_json = state
            .open(&wire, RECEIVER, SENDER, None, false)
            .expect("opened");
        let plaintext: serde_json::Value =
            serde_json::from_str(&plaintext_json).expect("plaintext json");
        assert_eq!(plaintext["blocks"][0]["body"], "sent by the facade");
        assert_eq!(plaintext["clientCreatedAt"], CREATED_AT);
        let envelope = local_material_from_profile_record(&state.record).expect("material");
        assert_eq!(
            *envelope.agreement_private_key(),
            *receiver.agreement_private_key()
        );
    }

    #[test]
    fn the_builder_rejects_malformed_inputs() {
        let sender = material(95);
        let receiver = material(96);
        let receiver_key = base64url::encode(&derive_agreement_public_key_bytes(&receiver));
        let valid = DmEnvelopeInput {
            sender_user_uuid: SENDER,
            receiver_user_uuid: RECEIVER,
            receiver_agreement_public_key_base64_url: &receiver_key,
            body: Some("body"),
            payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };

        let cases: [(&str, DmEnvelopeInput<'_>); 5] = [
            (
                "sender",
                DmEnvelopeInput {
                    sender_user_uuid: "not-a-uuid",
                    ..valid.clone()
                },
            ),
            (
                "receiver",
                DmEnvelopeInput {
                    receiver_user_uuid: "",
                    ..valid.clone()
                },
            ),
            (
                "message",
                DmEnvelopeInput {
                    message_uuid: "4444",
                    ..valid.clone()
                },
            ),
            (
                "key",
                DmEnvelopeInput {
                    message_key_id: "5555",
                    ..valid.clone()
                },
            ),
            (
                "created_at",
                DmEnvelopeInput {
                    created_at: "   ",
                    ..valid.clone()
                },
            ),
        ];
        for (case, input) in cases {
            assert_eq!(
                build_dm_wire(&mut CounterRng(3), &sender, &input),
                Err(FscpFacadeErrorCode::InvalidEnvelopeInput),
                "{case}"
            );
        }

        let bad_key = DmEnvelopeInput {
            receiver_agreement_public_key_base64_url: "AAAA",
            ..valid
        };
        assert_eq!(
            build_dm_wire(&mut CounterRng(3), &sender, &bad_key),
            Err(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );
    }

    #[test]
    fn persist_hands_only_the_sealed_envelope_to_the_callback_path() {
        let receiver = material(101);
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let mut sealer = RecordingSealer::new();

        let (first, first_revision) =
            block_on(persist_sealed_record(&state, OWNER, &mut sealer)).expect("first persist");
        assert_eq!(first_revision, 1);

        let envelope: ClientStateEnvelope = serde_json::from_str(&first).expect("envelope json");
        assert_eq!(envelope.kind, StateKind::FscpProfile);
        assert_eq!(envelope.revision, 1);
        assert_eq!(envelope.aead, Aead::Aes256Gcm);
        assert_eq!(envelope.key_id, "fscp-profile-dek-v1");
        assert_eq!(envelope.nonce.len(), Aead::Aes256Gcm.nonce_len());
        assert!(!envelope.ciphertext.is_empty());

        // No key material or plaintext record may cross the boundary: the payload carries the
        // envelope header and ciphertext only.
        for secret in [
            state.record.agreement_private_b64.as_str(),
            state.record.signing_private_b64.as_str(),
        ] {
            assert!(
                !first.contains(secret),
                "the sealed payload must not carry key material"
            );
        }
        let record_json = serde_json::to_string(&state.record).expect("record json");
        assert!(!first.contains(&record_json));
        assert!(!first.contains("agreementPrivateB64"));
        assert!(!first.contains("signingPrivateB64"));

        // The payload is the sealed record: it opens through the adapter, for this owner only.
        let opened = open_sealed(&sealer.key, &envelope, OWNER).expect("opens for the owner");
        assert_eq!(
            serde_json::from_slice::<FscpProfileRecord>(&opened).expect("record"),
            state.record
        );
        assert_eq!(
            open_sealed(&sealer.key, &envelope, RECEIVER),
            Err(FscpFacadeErrorCode::ForeignSealedState)
        );

        let (second, second_revision) =
            block_on(persist_sealed_record(&state, OWNER, &mut sealer)).expect("second persist");
        assert_eq!(second_revision, 2, "a second persist re-seals higher");
        let resealed: ClientStateEnvelope = serde_json::from_str(&second).expect("envelope json");
        assert_eq!(resealed.revision, 2);
        assert_eq!(sealer.sealed_records.borrow().len(), 2);
    }

    #[test]
    fn persist_refuses_an_empty_owner_and_a_foreign_profile() {
        let state = FscpSessionState::parse(&serialize(&material(102))).expect("state");

        let mut sealer = RecordingSealer::new();
        assert_eq!(
            block_on(persist_sealed_record(&state, "   ", &mut sealer)),
            Err(FscpFacadeErrorCode::InvalidOwner)
        );

        let mut foreign = RecordingSealer::with_foreign_profile();
        assert_eq!(
            block_on(persist_sealed_record(&state, OWNER, &mut foreign)),
            Err(FscpFacadeErrorCode::ForeignSealedState)
        );
        assert!(
            foreign.sealed_records.borrow().is_empty(),
            "a foreign profile is never overwritten"
        );
    }

    #[test]
    fn the_owner_is_normalised_before_sealing() {
        let state = FscpSessionState::parse(&serialize(&material(103))).expect("state");
        let mut sealer = RecordingSealer::new();

        let (_, revision) = block_on(persist_sealed_record(&state, "  ABCD-ef ", &mut sealer))
            .expect("persist with a padded owner");

        assert_eq!(revision, 1);
        let envelope = sealer.stored.borrow().clone().expect("stored envelope");
        assert!(
            open_sealed(&sealer.key, &envelope, "abcd-ef").is_ok(),
            "the envelope binds the normalised owner"
        );
        assert_eq!(
            open_sealed(&sealer.key, &envelope, "  ABCD-ef "),
            Err(FscpFacadeErrorCode::ForeignSealedState),
            "the raw owner is not the AAD"
        );
    }

    #[test]
    fn replay_verdicts_are_frozen() {
        assert_eq!(FSCP_REPLAY_VERDICT_FRESH, 0);
        assert_eq!(FSCP_REPLAY_VERDICT_EXACT_STORED_REPLAY, 1);
        assert_eq!(FSCP_REPLAY_VERDICT_DUPLICATE_WITHOUT_STORED_RESULT, 2);
        assert_eq!(ReplayVerdict::Fresh.code(), 0);
        assert_eq!(
            ReplayVerdict::DuplicateWithoutStoredResult.code(),
            FSCP_REPLAY_VERDICT_DUPLICATE_WITHOUT_STORED_RESULT
        );
    }

    #[test]
    fn the_gated_read_refuses_to_run_without_a_store() {
        let sender = material(111);
        let receiver = material(112);
        let wire = dm_wire(&sender, &receiver, "gated");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let mut gate = FscpReplayGate::new();

        assert_eq!(
            open_dm_gated(
                &state.material,
                &mut gate,
                None,
                &inbound(&wire, SENDER, false)
            ),
            Err(FscpFacadeErrorCode::ReplayStoreRequired)
        );
        assert_eq!(gate.version(), 0, "a refused call mutates nothing");
    }

    #[test]
    fn a_fresh_wire_is_decrypted_and_recorded() {
        let sender = material(113);
        let receiver = material(114);
        let wire = dm_wire(&sender, &receiver, "first delivery");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let mut gate = FscpReplayGate::new();
        let identity = replay_identity(OTHER_SENDER, MESSAGE, 0);

        assert_eq!(
            gate.classify_json(&identity).expect("check"),
            ReplayVerdict::Fresh
        );
        assert_eq!(gate.version(), 0, "a check never mutates");

        let result = open_dm_gated(
            &state.material,
            &mut gate,
            Some(&identity),
            &inbound(&wire, SENDER, false),
        )
        .expect("fresh read");
        let value: serde_json::Value = serde_json::from_str(&result).expect("verdict json");
        assert_eq!(value["verdict"], "fresh");
        assert_eq!(value["verdictCode"], 0);
        assert_eq!(value["plaintext"]["blocks"][0]["body"], "first delivery");

        assert_eq!(gate.version(), 1, "the accepted result is recorded");
        assert_eq!(
            gate.classify_json(&identity).expect("check"),
            ReplayVerdict::ExactStoredReplay {
                plaintext_json: serde_json::to_string(&serde_json::json!({
                    "type": "blocks",
                    "version": 1,
                    "blocks": [{ "kind": "text", "body": "first delivery" }],
                    "clientCreatedAt": CREATED_AT,
                }))
                .expect("plaintext json"),
            }
        );
        assert_eq!(
            gate.stored_plaintext_json(&identity).expect("stored"),
            Some(
                serde_json::to_string(&serde_json::json!({
                    "type": "blocks",
                    "version": 1,
                    "blocks": [{ "kind": "text", "body": "first delivery" }],
                    "clientCreatedAt": CREATED_AT,
                }))
                .expect("plaintext json")
            )
        );
    }

    #[test]
    fn a_duplicate_returns_the_stored_verdict_without_decrypting() {
        let sender = material(115);
        let receiver = material(116);
        let wire = dm_wire(&sender, &receiver, "delivered once");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let mut gate = FscpReplayGate::new();
        let identity = replay_identity(OTHER_SENDER, MESSAGE, 0);

        let first = open_dm_gated(
            &state.material,
            &mut gate,
            Some(&identity),
            &inbound(&wire, SENDER, false),
        )
        .expect("first delivery");
        assert_eq!(gate.version(), 1);

        // A replay carries a wire that no longer decrypts: returning the stored plaintext proves
        // the decrypt step was skipped, and the unchanged version proves nothing was recorded.
        let mut bytes = wire.into_bytes();
        let last = bytes.len() - 2;
        bytes[last] = if bytes[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).expect("utf8");
        let second = open_dm_gated(
            &state.material,
            &mut gate,
            Some(&identity),
            &inbound(&tampered, OTHER_SENDER, false),
        )
        .expect("replay");

        let replay: serde_json::Value = serde_json::from_str(&second).expect("verdict json");
        assert_eq!(replay["verdict"], "exact_stored_replay");
        assert_eq!(replay["verdictCode"], 1);
        assert_eq!(gate.version(), 1, "a duplicate mutates nothing");
        assert_eq!(
            replay["plaintext"],
            serde_json::from_str::<serde_json::Value>(&first).expect("first verdict")["plaintext"],
            "the stored verdict is the plaintext returned"
        );
    }

    #[test]
    fn a_position_only_duplicate_is_dropped_without_a_plaintext() {
        let sender = material(117);
        let receiver = material(118);
        let wire = dm_wire(&sender, &receiver, "consumed position");
        let state = FscpSessionState::parse(&serialize(&receiver)).expect("state");
        let mut gate = FscpReplayGate::new();
        let identity = replay_identity(OTHER_SENDER, MESSAGE, 7);

        gate.record_ratchet_position(&identity).expect("position");
        assert_eq!(gate.version(), 1);
        assert_eq!(
            gate.classify_json(&identity).expect("check"),
            ReplayVerdict::DuplicateWithoutStoredResult
        );
        assert_eq!(gate.stored_plaintext_json(&identity).expect("stored"), None);

        let result = open_dm_gated(
            &state.material,
            &mut gate,
            Some(&identity),
            &inbound(&wire, SENDER, false),
        )
        .expect("duplicate");
        let value: serde_json::Value = serde_json::from_str(&result).expect("verdict json");
        assert_eq!(value["verdict"], "duplicate_without_stored_result");
        assert_eq!(value["plaintext"], serde_json::Value::Null);
        assert_eq!(gate.version(), 1, "a duplicate mutates nothing");
    }

    #[test]
    fn a_message_uuid_with_other_coordinates_is_a_conflict() {
        let gate = {
            let mut gate = FscpReplayGate::new();
            gate.record(
                &parse_replay_identity(&replay_identity(OTHER_SENDER, MESSAGE, 1))
                    .expect("identity"),
                "{\"type\":\"blocks\",\"version\":1,\"blocks\":[]}",
            );
            gate
        };

        assert_eq!(
            gate.classify_json(&replay_identity(OTHER_SENDER, MESSAGE, 2)),
            Err(FscpFacadeErrorCode::ReplayIdentityConflict)
        );
        assert_eq!(
            gate.stored_plaintext_json(&replay_identity(OTHER_SENDER, MESSAGE, 2)),
            Err(FscpFacadeErrorCode::ReplayIdentityConflict)
        );
    }

    #[test]
    fn a_malformed_replay_identity_is_rejected() {
        let gate = FscpReplayGate::new();
        for identity in [
            String::new(),
            "{}".to_owned(),
            "not json".to_owned(),
            format!(
                "{{\"senderDeviceUuid\":\"{OTHER_SENDER}\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"{DH_PUBLIC}\"}}"
            ),
            format!(
                "{{\"senderDeviceUuid\":\"{OTHER_SENDER}\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"{DH_PUBLIC}\",\"ratchetN\":0,\"extra\":1}}"
            ),
            format!(
                "{{\"senderDeviceUuid\":\"nope\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"{DH_PUBLIC}\",\"ratchetN\":0}}"
            ),
            format!(
                "{{\"senderDeviceUuid\":\"{OTHER_SENDER}\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"  \",\"dhPublicBase64Url\":\"{DH_PUBLIC}\",\"ratchetN\":0}}"
            ),
            format!(
                "{{\"senderDeviceUuid\":\"{OTHER_SENDER}\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"AAAA\",\"ratchetN\":0}}"
            ),
            format!(
                "{{\"senderDeviceUuid\":\"{OTHER_SENDER}\",\"messageUuid\":\"{MESSAGE}\",\"sessionId\":\"{SESSION_ID}\",\"dhPublicBase64Url\":\"{DH_PUBLIC}\",\"ratchetN\":-1}}"
            ),
        ] {
            assert_eq!(
                gate.classify_json(&identity),
                Err(FscpFacadeErrorCode::InvalidReplayIdentity),
                "{identity}"
            );
        }
    }

    #[test]
    fn the_gate_debug_is_redacted() {
        let mut gate = FscpReplayGate::new();
        gate.record(
            &parse_replay_identity(&replay_identity(OTHER_SENDER, MESSAGE, 0)).expect("identity"),
            "{\"type\":\"blocks\",\"version\":1,\"blocks\":[{\"kind\":\"text\",\"body\":\"secret\"}]}",
        );

        let debug = format!("{gate:?}");
        assert!(!debug.contains("secret"), "{debug}");
        assert!(debug.contains("stored: 1"), "{debug}");
    }

    // ── Transport-free profile surface (ABI 3) ───────────────────────────────

    /// Server device id the profile summary reports.
    const DEVICE_UUID: &str = "77777777-7777-4777-8777-777777777777";
    /// Server-issued group id (a group is not derived from a user pair).
    const GROUP_CONVERSATION: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

    /// In-memory profile store: one record per normalised owner, like the sealed store.
    ///
    /// It is also the sealed writer, so a restore test can persist through it and read the result
    /// back through `profile_summary` without IndexedDB.
    struct MemoryStore {
        records: RefCell<BTreeMap<String, FscpProfileRecord>>,
        revision: RefCell<u64>,
        fail: bool,
    }

    impl MemoryStore {
        fn new() -> Self {
            Self {
                records: RefCell::new(BTreeMap::new()),
                revision: RefCell::new(0),
                fail: false,
            }
        }

        fn failing() -> Self {
            Self {
                fail: true,
                ..Self::new()
            }
        }

        fn len(&self) -> usize {
            self.records.borrow().len()
        }

        fn revision(&self) -> u64 {
            *self.revision.borrow()
        }
    }

    #[derive(Debug)]
    struct MemoryStoreError;

    impl fmt::Display for MemoryStoreError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("memory store failed")
        }
    }

    impl std::error::Error for MemoryStoreError {}

    impl KeyStorage for MemoryStore {
        type Error = MemoryStoreError;

        async fn get_profile(
            &self,
            owner_norm: &str,
        ) -> Result<Option<FscpProfileRecord>, Self::Error> {
            if self.fail {
                return Err(MemoryStoreError);
            }
            Ok(self.records.borrow().get(owner_norm).cloned())
        }

        async fn set_profile(
            &mut self,
            owner_norm: &str,
            record: &FscpProfileRecord,
        ) -> Result<(), Self::Error> {
            if self.fail {
                return Err(MemoryStoreError);
            }
            self.records
                .borrow_mut()
                .insert(owner_norm.to_owned(), record.clone());
            Ok(())
        }

        async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
            if self.fail {
                return Err(MemoryStoreError);
            }
            self.records.borrow_mut().remove(owner_norm);
            Ok(())
        }

        async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
            if self.fail {
                return Err(MemoryStoreError);
            }
            self.records.borrow_mut().clear();
            Ok(())
        }
    }

    impl FacadeStore for MemoryStore {
        fn error_code(_error: &MemoryStoreError) -> FscpFacadeErrorCode {
            FscpFacadeErrorCode::SealedStateUnavailable
        }
    }

    /// Sealed writer of the double: the real envelope format, the record lands back in the map.
    impl FscpStateSealer for MemoryStore {
        async fn seal_profile(
            &mut self,
            owner_norm: &str,
            record: &FscpProfileRecord,
        ) -> Result<ClientStateEnvelope, FscpFacadeErrorCode> {
            if self.fail {
                return Err(FscpFacadeErrorCode::SealedStateUnavailable);
            }
            let revision = self.revision().saturating_add(1);
            let nonce = [0x31_u8; 12];
            let plaintext = serde_json::to_vec(record)
                .map_err(|_| FscpFacadeErrorCode::SessionStateSerialization)?;
            let header = EnvelopeHeader {
                kind: StateKind::FscpProfile,
                revision,
                key_id: "fscp-profile-dek-v1",
                aead: Aead::Aes256Gcm,
                nonce: &nonce,
                account_id: owner_norm,
                profile_id: PROFILE_ID,
            };
            let key = TestKey(vec![0x5a, 0x11, 0x03, 0x77]);
            let envelope = seal_state(&XorAead, &key, &header, &plaintext)
                .await
                .map_err(|error| match error {
                    StateError::Adapter(_) => FscpFacadeErrorCode::SealedStateUnavailable,
                    StateError::Envelope(_) => FscpFacadeErrorCode::SessionStateSerialization,
                })?;
            self.records
                .borrow_mut()
                .insert(owner_norm.to_owned(), record.clone());
            *self.revision.borrow_mut() = revision;
            Ok(envelope)
        }
    }

    /// A stored record for `material`, bound to an optional server device id.
    fn record_for(material: &FscpLocalMaterial, device_uuid: Option<&str>) -> FscpProfileRecord {
        let bound = material.with_device_uuid_from_server(device_uuid.map(str::to_owned));
        profile_record_from_local_material(&bound)
    }

    /// A store holding `material` under `owner`.
    fn stored(owner: &str, material: &FscpLocalMaterial) -> MemoryStore {
        let mut store = MemoryStore::new();
        block_on(store.set_profile(owner, &record_for(material, None))).expect("stored profile");
        store
    }

    /// Assert the private halves of `record` never appear in `json`.
    ///
    /// A 32-byte base64url token on its own proves nothing — every X25519 and Ed25519 *public* key
    /// is 32 bytes and the summary exists to publish them — so the check pins the secret values
    /// themselves: the epoch agreement scalar, the epoch signing secret and both device halves.
    fn assert_no_profile_secrets(json: &str, record: &FscpProfileRecord) {
        for secret in [
            record.agreement_private_b64.as_str(),
            record.signing_private_b64.as_str(),
        ] {
            assert!(!json.contains(secret), "epoch key material leaked: {json}");
        }
        for secret in [
            record.device_agreement_private_b64.as_deref(),
            record.device_signing_private_b64.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            assert!(!json.contains(secret), "device key material leaked: {json}");
        }
    }

    fn signing_public_base64_url(material: &FscpLocalMaterial) -> String {
        let keypair = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key())
            .expect("signing keypair");
        base64url::encode(keypair.public_key().as_bytes())
    }

    #[test]
    fn the_profile_summary_publishes_only_public_halves() {
        let device = material(201);
        let profile = material(202).with_device_keys(FscpDeviceKeys::new(
            *device.agreement_private_key(),
            *device.signing_private_key(),
        ));
        let record = record_for(&profile, Some(DEVICE_UUID));
        let mut store = MemoryStore::new();
        block_on(store.set_profile(SENDER, &record)).expect("stored profile");

        // A padded, uppercase owner resolves to the same profile and is normalised in the output.
        let padded = format!("  {}  ", SENDER.to_uppercase());
        let json = block_on(profile_summary(&store, &padded))
            .expect("summary")
            .expect("stored profile");
        let value: Value = serde_json::from_str(&json).expect("summary json");

        assert_eq!(value["ownerUserUuid"], SENDER);
        assert_eq!(value["deviceKeyId"], DEVICE_UUID);
        assert_eq!(value["keyEpochId"], BOOTSTRAP_KEY_EPOCH_ID.to_string());
        assert_eq!(
            value["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&profile)
        );
        assert_eq!(
            value["deviceAgreementPublicKeyBase64Url"],
            device_agreement_public_key_base64_url(&profile)
        );
        assert_eq!(
            value["signingPublicKeyBase64Url"],
            signing_public_base64_url(&profile)
        );
        assert_eq!(
            value["deviceSigningPublicKeyBase64Url"],
            device_signing_public_key_base64_url(&profile).expect("device signing key")
        );
        assert_eq!(value["hasDeviceHalves"], true);
        // The device halves differ from the epoch halves in this fixture, so the two fields above
        // are not the same value by accident.
        assert_ne!(
            value["deviceAgreementPublicKeyBase64Url"],
            value["agreementPublicKeyBase64Url"]
        );
        assert_no_profile_secrets(&json, &record);

        // A legacy profile without device halves reports so and echoes no device id.
        let legacy = material(203);
        let legacy_record = record_for(&legacy, None);
        let mut legacy_store = MemoryStore::new();
        block_on(legacy_store.set_profile(SENDER, &legacy_record)).expect("stored profile");
        let legacy_json = block_on(profile_summary(&legacy_store, SENDER))
            .expect("summary")
            .expect("stored profile");
        let legacy_value: Value = serde_json::from_str(&legacy_json).expect("summary json");
        assert_eq!(legacy_value["hasDeviceHalves"], false);
        assert_eq!(legacy_value["deviceKeyId"], Value::Null);
        assert_no_profile_secrets(&legacy_json, &legacy_record);
    }

    #[test]
    fn a_missing_or_corrupt_profile_fails_closed() {
        let empty = MemoryStore::new();
        assert!(
            block_on(profile_summary(&empty, SENDER))
                .expect("a missing profile is not an error")
                .is_none()
        );
        assert_eq!(
            block_on(load_material(&empty, SENDER)).err(),
            Some(FscpFacadeErrorCode::ProfileNotStored)
        );

        // An authenticated record that does not decode into material is a corrupt profile.
        let broken = FscpProfileRecord {
            agreement_private_b64: "AAAA".to_owned(),
            signing_private_b64: "AAAA".to_owned(),
            device_uuid_from_server: None,
            device_agreement_private_b64: None,
            device_signing_private_b64: None,
            pending_device_epoch: None,
        };
        let mut store = MemoryStore::new();
        block_on(store.set_profile(SENDER, &broken)).expect("stored profile");
        assert_eq!(
            block_on(profile_summary(&store, SENDER)).err(),
            Some(FscpFacadeErrorCode::InvalidSessionState)
        );

        // A failing store keeps its own code instead of being read as a missing profile.
        let mut failing = MemoryStore::failing();
        assert_eq!(
            block_on(clear_profile(&mut failing, SENDER)).err(),
            Some(FscpFacadeErrorCode::SealedStateUnavailable)
        );
        assert_eq!(
            block_on(profile_summary(&MemoryStore::failing(), SENDER)).err(),
            Some(FscpFacadeErrorCode::SealedStateUnavailable)
        );
    }

    #[test]
    fn profile_persist_seals_the_record_and_reports_the_revision() {
        let profile = material(204);
        let record = record_for(&profile, None);
        let record_json = serialize(&profile);
        let mut sealer = RecordingSealer::new();

        let first = block_on(persist_profile_json(&record_json, SENDER, &mut sealer))
            .expect("first persist");
        assert_eq!(first, "{\"revision\":1}");
        assert_no_profile_secrets(&first, &record);
        let second = block_on(persist_profile_json(&record_json, SENDER, &mut sealer))
            .expect("second persist");
        assert_eq!(second, "{\"revision\":2}");
        assert_eq!(sealer.sealed_records.borrow().len(), 2);
    }

    #[test]
    fn profile_persist_validates_before_any_write() {
        for blob in ["", "{}", "not json", "[]"] {
            let mut sealer = RecordingSealer::new();
            assert_eq!(
                block_on(persist_profile_json(blob, SENDER, &mut sealer)).err(),
                Some(FscpFacadeErrorCode::InvalidSessionState),
                "{blob:?}"
            );
            assert!(
                sealer.sealed_records.borrow().is_empty(),
                "a rejected record must not be sealed"
            );
        }

        let profile = material(205);
        let record_json = serialize(&profile);
        assert_eq!(
            block_on(persist_profile_json(
                &record_json,
                "   ",
                &mut RecordingSealer::new()
            ))
            .err(),
            Some(FscpFacadeErrorCode::InvalidOwner)
        );
        let mut foreign = RecordingSealer::with_foreign_profile();
        assert_eq!(
            block_on(persist_profile_json(&record_json, SENDER, &mut foreign)).err(),
            Some(FscpFacadeErrorCode::ForeignSealedState)
        );
        assert!(foreign.sealed_records.borrow().is_empty());
    }

    #[test]
    fn profile_clear_follows_the_empty_owner_no_op_rule() {
        let profile = material(206);
        let mut store = stored(SENDER, &profile);

        block_on(clear_profile(&mut store, "   ")).expect("an empty owner clears nothing");
        assert_eq!(store.len(), 1);

        block_on(clear_profile(&mut store, &SENDER.to_uppercase())).expect("cleared");
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn the_password_backup_restores_the_stored_profile() {
        let profile = material(207);
        let record = record_for(&profile, None);
        let params = KeyBackupParams {
            password: "correct horse battery",
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "88888888-8888-4888-8888-888888888888",
            kdf: None,
        };

        let payload_json = sealed_key_backup_json(SENDER, &params, &profile, &mut CounterRng(9))
            .expect("sealed backup");
        assert_no_profile_secrets(&payload_json, &record);
        let payload: Value = serde_json::from_str(&payload_json).expect("payload json");
        assert_eq!(payload["version"], 1);
        assert_eq!(payload["backupRevision"], 1);
        assert_eq!(
            payload["backupKeyId"],
            "88888888-8888-4888-8888-888888888888"
        );
        assert_eq!(payload["userUuid"], SENDER);
        assert_eq!(
            payload["primaryKeyEpochId"],
            BOOTSTRAP_KEY_EPOCH_ID.to_string()
        );
        assert!(
            payload["ciphertextBase64Url"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "the sealed body is not empty"
        );

        // The origin holds another profile first; the restore replaces it after a clear.
        let mut store = stored(SENDER, &material(209));
        block_on(clear_profile(&mut store, SENDER)).expect("cleared");
        assert!(
            block_on(profile_summary(&store, SENDER))
                .expect("load")
                .is_none()
        );

        let plaintext = decrypt_key_backup_payload(&payload_json, "correct horse battery", SENDER)
            .expect("authenticated backup");
        let restored =
            block_on(restore_into_store(SENDER, &plaintext, &mut store)).expect("restored");
        assert_no_profile_secrets(&restored, &record);
        let value: Value = serde_json::from_str(&restored).expect("restore json");
        assert_eq!(value["ownerUserUuid"], SENDER);
        assert_eq!(value["revision"], 1);
        assert_eq!(
            value["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&profile)
        );
        assert_eq!(
            value["signingPublicKeyBase64Url"],
            signing_public_base64_url(&profile)
        );
        assert_eq!(store.revision(), 1);

        // `fscp_profile_load` reads the restored profile back with the same public keys.
        let loaded = block_on(profile_summary(&store, SENDER))
            .expect("load")
            .expect("restored profile");
        let loaded: Value = serde_json::from_str(&loaded).expect("load json");
        assert_eq!(
            loaded["agreementPublicKeyBase64Url"],
            value["agreementPublicKeyBase64Url"]
        );
        assert_eq!(
            loaded["signingPublicKeyBase64Url"],
            value["signingPublicKeyBase64Url"]
        );
        assert_eq!(loaded["hasDeviceHalves"], false);
    }

    #[test]
    fn a_restore_refuses_a_backup_of_another_account() {
        let profile = material(212);
        let params = KeyBackupParams {
            password: "correct horse battery",
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "88888888-8888-4888-8888-888888888888",
            kdf: None,
        };
        let payload_json = sealed_key_backup_json(SENDER, &params, &profile, &mut CounterRng(12))
            .expect("sealed backup");

        // The store belongs to another account; the authenticated payload names SENDER, so the
        // restore must refuse before it touches the store.
        let store = stored(RECEIVER, &material(213));
        let before = block_on(profile_summary(&store, RECEIVER)).expect("load");
        assert_eq!(
            decrypt_key_backup_payload(&payload_json, "correct horse battery", RECEIVER).err(),
            Some(FscpFacadeErrorCode::BackupOwnerMismatch)
        );
        let after = block_on(profile_summary(&store, RECEIVER)).expect("load");
        assert_eq!(before, after);
    }

    #[test]
    fn a_wrong_password_leaves_the_stored_profile_untouched() {
        let profile = material(208);
        let params = KeyBackupParams {
            password: "correct horse battery",
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "88888888-8888-4888-8888-888888888888",
            kdf: None,
        };
        let payload_json = sealed_key_backup_json(SENDER, &params, &profile, &mut CounterRng(10))
            .expect("sealed backup");

        let store = stored(SENDER, &material(210));
        let before = block_on(profile_summary(&store, SENDER))
            .expect("load")
            .expect("stored profile");

        assert_eq!(
            decrypt_key_backup_payload(&payload_json, "wrong password", SENDER).err(),
            Some(FscpFacadeErrorCode::BackupAuthFailed)
        );
        assert_eq!(store.revision(), 0, "a failed auth never seals");
        assert_eq!(
            block_on(profile_summary(&store, SENDER)).expect("load"),
            Some(before),
            "the pre-restore profile must survive a failed restore"
        );

        // After a clear the same failure leaves the origin empty instead of writing a profile.
        let mut empty = MemoryStore::new();
        block_on(clear_profile(&mut empty, SENDER)).expect("cleared");
        assert_eq!(
            decrypt_key_backup_payload(&payload_json, "wrong password", SENDER).err(),
            Some(FscpFacadeErrorCode::BackupAuthFailed)
        );
        assert!(
            block_on(profile_summary(&empty, SENDER))
                .expect("load")
                .is_none()
        );
        assert_eq!(empty.revision(), 0);

        for broken in ["not json", "{}", "[]"] {
            assert_eq!(
                decrypt_key_backup_payload(broken, "correct horse battery", SENDER).err(),
                Some(FscpFacadeErrorCode::InvalidBackupPayload),
                "{broken:?}"
            );
        }
    }

    #[test]
    fn the_recovery_backup_restores_the_stored_profile() {
        let profile = material(211);
        let record = record_for(&profile, None);
        let phrase = recovery_phrase_from_rng(&mut CounterRng(11)).expect("phrase");
        let params = RecoveryBackupParams {
            recovery_phrase: &phrase,
            recovery_revision: 1,
            epoch_set_revision: 1,
            recovery_key_id: "99999999-9999-4999-8999-999999999999",
            wordlist_id: None,
            words_count: None,
            kdf: None,
        };
        let payload_json =
            sealed_recovery_backup_json(SENDER, &params, &profile, &mut CounterRng(12))
                .expect("sealed backup");
        assert_no_profile_secrets(&payload_json, &record);
        let payload: Value = serde_json::from_str(&payload_json).expect("payload json");
        assert_eq!(payload["recoveryRevision"], 1);
        assert_eq!(
            payload["recoveryKeyId"],
            "99999999-9999-4999-8999-999999999999"
        );
        assert_eq!(payload["wordlist"]["wordsCount"], 12);

        // The phrase is trimmed on both sides, exactly like the kernel's `recoveryPhrase.trim()`.
        let padded = format!("  {phrase}  ");
        let mut store = stored(SENDER, &material(212));
        block_on(clear_profile(&mut store, SENDER)).expect("cleared");
        let plaintext = decrypt_recovery_backup_payload(&payload_json, &padded, SENDER)
            .expect("authenticated backup");
        let restored =
            block_on(restore_into_store(SENDER, &plaintext, &mut store)).expect("restored");
        assert_no_profile_secrets(&restored, &record);
        let value: Value = serde_json::from_str(&restored).expect("restore json");
        assert_eq!(
            value["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&profile)
        );
        assert_eq!(
            value["signingPublicKeyBase64Url"],
            signing_public_base64_url(&profile)
        );

        let loaded = block_on(profile_summary(&store, SENDER))
            .expect("load")
            .expect("restored profile");
        let loaded: Value = serde_json::from_str(&loaded).expect("load json");
        assert_eq!(
            loaded["signingPublicKeyBase64Url"],
            signing_public_base64_url(&profile)
        );

        assert_eq!(
            decrypt_recovery_backup_payload(&payload_json, "abandon abandon abandon", SENDER).err(),
            Some(FscpFacadeErrorCode::BackupAuthFailed)
        );
        assert_eq!(
            decrypt_recovery_backup_payload("{}", &phrase, SENDER).err(),
            Some(FscpFacadeErrorCode::InvalidBackupPayload)
        );
    }

    #[test]
    fn a_restore_refuses_plaintext_without_the_primary_epoch() {
        let mut store = stored(SENDER, &material(213));
        let before = block_on(profile_summary(&store, SENDER)).expect("load");
        let plaintext = KeyBackupPlaintext {
            primary_key_epoch_id: "00000000-0000-4000-8000-0000000000ff".to_owned(),
            key_epochs: Vec::new(),
        };

        assert_eq!(
            block_on(restore_into_store(SENDER, &plaintext, &mut store)).err(),
            Some(FscpFacadeErrorCode::BackupMalformed)
        );
        assert_eq!(store.revision(), 0, "a refused restore never seals");
        assert_eq!(
            block_on(profile_summary(&store, SENDER)).expect("load"),
            before
        );
    }

    #[test]
    fn the_bootstrap_summary_carries_no_private_half() {
        let profile = material(209);
        let record = record_for(&profile, None);

        let json = bootstrap_summary_json(&profile).expect("summary");
        let value: Value = serde_json::from_str(&json).expect("summary json");
        assert_eq!(
            value["primaryKeyEpochId"],
            BOOTSTRAP_KEY_EPOCH_ID.to_string()
        );
        assert_eq!(
            value["keyEpochs"][0]["keyEpochId"],
            BOOTSTRAP_KEY_EPOCH_ID.to_string()
        );
        assert_eq!(value["keyEpochs"][0]["status"], "active");
        assert_eq!(value["keyEpochs"][0]["conversationKeyBackupCount"], 0);
        assert_eq!(
            value["keyEpochs"][0]["epochAccountIdentityPublicKeyBase64Url"],
            signing_public_base64_url(&profile)
        );
        assert_no_profile_secrets(&json, &record);
        assert!(
            !json.contains("rootKeyBase64Url")
                && !json.contains("epochAccountIdentityPrivateKeyBase64Url"),
            "the projection must not name the private fields: {json}"
        );
    }

    #[test]
    fn the_recovery_phrase_helpers_roundtrip() {
        let phrase = recovery_phrase_from_rng(&mut CounterRng(13)).expect("phrase");
        let messy = format!("  {}  ", phrase.to_uppercase());

        assert_eq!(fscp_recovery_phrase_normalize(&messy), phrase);
        assert_eq!(
            fscp_recovery_phrase_normalize("  Abandon   ABLE "),
            "abandon able"
        );
        // `null` means well-formed; a string is the kernel's UI message.
        assert_eq!(fscp_recovery_phrase_validate(&messy), None);
        assert_eq!(
            fscp_recovery_phrase_validate(""),
            Some("Введите ключ-фразу.".to_owned())
        );
        assert!(fscp_recovery_phrase_validate("abandon abandon").is_some());
        assert!(fscp_recovery_phrase_validate(&phrase.replacen(' ', " zzzz ", 1)).is_some());
    }

    #[test]
    fn the_key_free_builder_keeps_the_frozen_text_wire_and_seals_a_payload() {
        let sender = material(91);
        let receiver = material(92);
        let receiver_key = base64url::encode(&derive_agreement_public_key_bytes(&receiver));
        let text = DmEnvelopeInput {
            sender_user_uuid: SENDER,
            receiver_user_uuid: RECEIVER,
            receiver_agreement_public_key_base64_url: &receiver_key,
            body: Some("golden"),
            payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };

        // Text-only regression: the payload-aware builder must not move the frozen v1 bytes.
        assert_eq!(
            build_dm_wire(&mut CounterRng(7), &sender, &text).expect("text wire"),
            GOLDEN_V1_WIRE
        );

        let payload = serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": "payload body" }],
            "clientCreatedAt": CREATED_AT,
            "replyTo": {
                "messageUuid": MESSAGE,
                "authorDisplayName": "Peer",
                "preview": "earlier",
            },
        });
        let with_payload = DmEnvelopeInput {
            body: None,
            payload: Some(&payload),
            ..text.clone()
        };
        let wire = build_dm_wire(&mut CounterRng(7), &sender, &with_payload).expect("payload wire");
        assert_ne!(wire, GOLDEN_V1_WIRE, "a payload is not the text-only wire");

        let opened = open_dm_unpinned_json(
            &receiver,
            &DmOpenParams {
                wire: &wire,
                viewer_user_uuid: RECEIVER,
                allow_unsigned_legacy: false,
            },
        )
        .expect("opened");
        let opened: Value = serde_json::from_str(&opened).expect("opened json");
        let plaintext: Value =
            serde_json::from_str(opened["plaintextJson"].as_str().expect("plaintext"))
                .expect("plaintext json");
        assert_eq!(plaintext, payload);
        let envelope: Value =
            serde_json::from_str(opened["envelopeJson"].as_str().expect("envelope"))
                .expect("envelope json");
        assert_eq!(envelope["messageUuid"], MESSAGE);
        assert_eq!(envelope["senderUserUuid"], SENDER);
        assert_eq!(
            envelope["conversationUuid"],
            dm_conversation_uuid_value(SENDER, RECEIVER).expect("conversation id")
        );

        // Exactly one plaintext source.
        let both = DmEnvelopeInput {
            body: Some("golden"),
            payload: Some(&payload),
            ..text.clone()
        };
        assert_eq!(
            build_dm_wire(&mut CounterRng(7), &sender, &both).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );
        let neither = DmEnvelopeInput {
            body: None,
            payload: None,
            ..text.clone()
        };
        assert_eq!(
            build_dm_wire(&mut CounterRng(7), &sender, &neither).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );
    }

    #[test]
    fn the_unpinned_open_rejects_an_unknown_wire() {
        let profile = material(212);
        let params = DmOpenParams {
            wire: "not a wire",
            viewer_user_uuid: RECEIVER,
            allow_unsigned_legacy: false,
        };

        assert_eq!(
            open_dm_unpinned_json(&profile, &params).err(),
            Some(FscpFacadeErrorCode::NotFscpWire)
        );
    }

    #[test]
    fn the_group_wire_roundtrips() {
        let sender = material(213);
        let receiver = material(214);
        let params = GroupWireParams {
            conversation_uuid: GROUP_CONVERSATION,
            sender_user_uuid: SENDER,
            recipients: vec![FscpGroupRecipientInput {
                user_uuid: Uuid::parse_str(RECEIVER).expect("receiver uuid"),
                agreement_public_key: derive_agreement_public_key_bytes(&receiver),
            }],
            message_body: Some("group hello"),
            message_payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };

        let wire =
            build_group_wire(&mut CounterRng(17), SENDER, &sender, &params).expect("group wire");
        assert!(wire.starts_with("fscpg1:"), "group wire prefix");
        assert_ne!(wire, GOLDEN_V1_WIRE);

        let opened = open_group_wire_json(&receiver, &wire, RECEIVER).expect("opened");
        let value: Value = serde_json::from_str(&opened).expect("opened json");
        assert_eq!(value["plaintext"]["blocks"][0]["body"], "group hello");
        assert_eq!(value["conversationUuid"], GROUP_CONVERSATION);
        assert_eq!(value["messageUuid"], MESSAGE);
        assert_eq!(value["senderUserUuid"], SENDER);
        assert_eq!(value["createdAt"], CREATED_AT);

        assert_eq!(
            open_group_wire_json(&receiver, "fscp1:not a group", RECEIVER).err(),
            Some(FscpFacadeErrorCode::NotFscpWire)
        );
        // A viewer outside the roster has no recipient row.
        assert_eq!(
            open_group_wire_json(&receiver, &wire, OTHER_SENDER).err(),
            Some(FscpFacadeErrorCode::NoRecipientEntry)
        );
    }

    #[test]
    fn the_group_builder_rejects_an_oversized_roster() {
        let sender = material(215);
        let key = derive_agreement_public_key_bytes(&material(216));
        let recipients: Vec<FscpGroupRecipientInput> = (0..128_u128)
            .map(|index| FscpGroupRecipientInput {
                user_uuid: Uuid::from_u128(index + 1),
                agreement_public_key: key,
            })
            .collect();
        let params = GroupWireParams {
            conversation_uuid: GROUP_CONVERSATION,
            sender_user_uuid: SENDER,
            recipients,
            message_body: Some("too many"),
            message_payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };

        assert_eq!(
            build_group_wire(&mut CounterRng(18), SENDER, &sender, &params).err(),
            Some(FscpFacadeErrorCode::InvalidBuildInput)
        );
    }

    #[test]
    fn the_organizer_wire_roundtrips() {
        let owner = material(217);
        let state = serde_json::json!({
            "type": "chat-organizer",
            "version": 1,
            "entities": [],
            "archivedByPeer": {},
            "mutedByPeer": {},
            "archivedByConversation": {},
            "mutedByConversation": {},
            "clientUpdatedAt": CREATED_AT,
        });
        let params = OrganizerWireParams {
            revision: 1,
            state: state.clone(),
            updated_at: CREATED_AT,
            now_ms: 0,
        };

        let wire = build_organizer_wire(&mut CounterRng(19), SENDER, &owner, &params)
            .expect("organizer wire");
        assert!(wire.starts_with("fscporg1:"), "organizer wire prefix");

        let open_params = OrganizerOpenParams {
            wire: &wire,
            created_at_ms: 0,
            client_updated_at: CREATED_AT,
        };
        let opened = open_organizer_wire_json(SENDER, &owner, &open_params).expect("opened");
        let value: Value = serde_json::from_str(&opened).expect("opened json");
        assert_eq!(value["revision"], 1);
        assert_eq!(value["updatedAt"], CREATED_AT);
        assert_eq!(value["state"], state);

        // The blob belongs to its owner: another account has no row for it.
        assert_eq!(
            open_organizer_wire_json(RECEIVER, &owner, &open_params).err(),
            Some(FscpFacadeErrorCode::NoRecipientEntry)
        );
        assert_eq!(
            build_organizer_wire(
                &mut CounterRng(19),
                SENDER,
                &owner,
                &OrganizerWireParams {
                    revision: 0,
                    ..params
                }
            )
            .err(),
            Some(FscpFacadeErrorCode::InvalidBuildInput)
        );
    }

    #[test]
    fn the_organizer_builder_rejects_an_oversized_state() {
        let owner = material(218);
        let entities: Vec<Value> = (0..65)
            .map(|index| {
                serde_json::json!({
                    "id": format!("fld_{index}"),
                    "kind": "folder",
                    "label": "Folder",
                    "memberPeerUuids": [],
                    "memberConversationUuids": [],
                    "createdAtMs": 0,
                })
            })
            .collect();
        let params = OrganizerWireParams {
            revision: 1,
            state: serde_json::json!({
                "type": "chat-organizer",
                "version": 1,
                "entities": entities,
                "archivedByPeer": {},
                "mutedByPeer": {},
                "archivedByConversation": {},
                "mutedByConversation": {},
                "clientUpdatedAt": CREATED_AT,
            }),
            updated_at: CREATED_AT,
            now_ms: 0,
        };

        assert_eq!(
            build_organizer_wire(&mut CounterRng(20), SENDER, &owner, &params).err(),
            Some(FscpFacadeErrorCode::InvalidBuildInput)
        );
    }

    #[test]
    fn the_preview_and_the_wire_guards_are_frozen() {
        let plaintext = serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [
                { "kind": "text", "body": " hello " },
                { "kind": "text", "body": "world" },
            ],
        });
        assert_eq!(
            plaintext_preview_json(&plaintext.to_string()).expect("preview"),
            "hello · world"
        );
        for broken in ["not json", "{}", "[]"] {
            assert_eq!(
                plaintext_preview_json(broken).err(),
                Some(FscpFacadeErrorCode::MalformedPlaintext),
                "{broken:?}"
            );
        }

        assert!(fscp_is_dm_wire(Some("fscp1:abc".to_owned())));
        assert!(!fscp_is_dm_wire(Some("fscpg1:abc".to_owned())));
        assert!(!fscp_is_dm_wire(None));
        assert!(!fscp_is_dm_wire(Some(String::new())));

        assert!(fscp_is_group_wire(Some("fscpg1:abc".to_owned())));
        assert!(!fscp_is_group_wire(Some("fscp1:abc".to_owned())));
        assert!(!fscp_is_group_wire(None));

        assert!(fscp_is_organizer_wire(Some("fscporg1:abc".to_owned())));
        assert!(!fscp_is_organizer_wire(Some("fscpg1:abc".to_owned())));
        assert!(!fscp_is_organizer_wire(None));
    }

    #[test]
    fn the_dm_conversation_uuid_matches_the_kernel_derivation() {
        let forward = dm_conversation_uuid_value(SENDER, RECEIVER).expect("conversation id");
        let reversed = dm_conversation_uuid_value(RECEIVER, SENDER).expect("conversation id");
        assert_eq!(forward, reversed);
        // The frozen v1 wire carries the value `fscp_core::dm_conversation_uuid` produced, so this
        // pins the mirror to the kernel instead of to itself.
        assert_eq!(forward, "52abff2c-0064-5740-8062-e4d72a7f6c5f");
        let encoded = GOLDEN_V1_WIRE
            .strip_prefix("fscp1:")
            .expect("frozen wire prefix");
        let wire: Value = serde_json::from_slice(&base64url::decode(encoded).expect("base64"))
            .expect("wire json");
        assert_eq!(wire["conversationUuid"], forward);

        assert_eq!(
            dm_conversation_uuid_value("nope", RECEIVER).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );
    }

    #[test]
    fn the_params_parsers_are_strict() {
        for raw in ["", "not json", "[]", "null"] {
            assert_eq!(
                params_object(raw).err(),
                Some(FscpFacadeErrorCode::InvalidParams),
                "{raw:?}"
            );
        }

        let map = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_store_params(&map).expect("store").profile_id,
            PROFILE_ID
        );
        assert_eq!(
            reject_unknown_fields(&map, &["ownerUserUuid"]).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let missing =
            params_object(&format!("{{\"ownerUserUuid\":\"{SENDER}\"}}")).expect("params");
        assert_eq!(
            parse_store_params(&missing).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let dm_ok = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"senderUserUuid\":\"{SENDER}\",\"receiverUserUuid\":\"{RECEIVER}\",\
             \"receiverAgreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\
             \"messageBody\":\"hi\",\"messageUuid\":\"{MESSAGE}\",\
             \"messageKeyId\":\"{MESSAGE_KEY}\",\"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        let parsed = parse_dm_build_params(&dm_ok).expect("dm build params");
        assert_eq!(parsed.sender_user_uuid, SENDER);
        assert_eq!(parsed.receiver_user_uuid, RECEIVER);
        assert_eq!(parsed.message_body, Some("hi"));
        assert!(parsed.message_payload.is_none());

        let group_ok = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"conversationUuid\":\"{GROUP_CONVERSATION}\",\"senderUserUuid\":\"{SENDER}\",\
             \"recipients\":[{{\"userUuid\":\"{RECEIVER}\",\
             \"agreementPublicKeyBase64Url\":\"{DH_PUBLIC}\"}}],\
             \"messageBody\":\"hi\",\"messageUuid\":\"{MESSAGE}\",\
             \"messageKeyId\":\"{MESSAGE_KEY}\",\"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        let parsed = parse_group_wire_params(&group_ok).expect("group wire params");
        assert_eq!(parsed.conversation_uuid, GROUP_CONVERSATION);
        assert_eq!(parsed.message_body, Some("hi"));
        assert_eq!(parsed.recipients.len(), 1);
        assert_eq!(
            parsed.recipients[0].user_uuid,
            Uuid::parse_str(RECEIVER).expect("receiver uuid")
        );

        // Both plaintext sources is a build-input error, not a shape error.
        let both = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"senderUserUuid\":\"{SENDER}\",\"receiverUserUuid\":\"{RECEIVER}\",\
             \"receiverAgreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\
             \"messageBody\":\"hi\",\"messagePayload\":{{\"type\":\"blocks\"}},\
             \"messageUuid\":\"{MESSAGE}\",\"messageKeyId\":\"{MESSAGE_KEY}\",\
             \"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_dm_build_params(&both).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );
        let message_payload = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"senderUserUuid\":\"{SENDER}\",\"receiverUserUuid\":\"{RECEIVER}\",\
             \"receiverAgreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\n             \"messagePayload\":[1,2],\n             \"messageUuid\":\"{MESSAGE}\",\"messageKeyId\":\"{MESSAGE_KEY}\",\
             \"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_dm_build_params(&message_payload).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );

        // KDF overrides are read strictly: an unknown key is a shape error, explicit costs must
        // stay inside the production window, and recovery needs its stricter pass floor.
        let kdf =
            params_object("{\"kdf\":{\"memoryKiB\":65536,\"iterations\":3}}").expect("params");
        let overrides = parse_kdf(&kdf).expect("kdf").expect("present");
        assert_eq!(overrides.memory_kib, Some(65536));
        assert_eq!(overrides.iterations, Some(3));
        let bad_kdf = params_object("{\"kdf\":{\"memory\":1}}").expect("params");
        assert_eq!(
            parse_kdf(&bad_kdf).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let huge_memory = params_object("{\"kdf\":{\"memoryKiB\":262145}}").expect("params");
        assert_eq!(
            parse_kdf(&huge_memory).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let huge_iterations = params_object("{\"kdf\":{\"iterations\":17}}").expect("params");
        assert_eq!(
            parse_kdf(&huge_iterations).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        // A recipient row carries exactly the two fields and a 32-byte key.
        let group = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"conversationUuid\":\"{GROUP_CONVERSATION}\",\"senderUserUuid\":\"{SENDER}\",\n             \"recipients\":[{{\"userUuid\":\"{RECEIVER}\",\
             \"agreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\"extra\":1}}],\n             \"messageBody\":\"hi\",\"messageUuid\":\"{MESSAGE}\",\
             \"messageKeyId\":\"{MESSAGE_KEY}\",\"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_group_wire_params(&group).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let short_key = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"conversationUuid\":\"{GROUP_CONVERSATION}\",\"senderUserUuid\":\"{SENDER}\",\n             \"recipients\":[{{\"userUuid\":\"{RECEIVER}\",\n             \"agreementPublicKeyBase64Url\":\"AAAA\"}}],\n             \"messageBody\":\"hi\",\"messageUuid\":\"{MESSAGE}\",\
             \"messageKeyId\":\"{MESSAGE_KEY}\",\"createdAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_group_wire_params(&short_key).err(),
            Some(FscpFacadeErrorCode::InvalidEnvelopeInput)
        );

        // Every remaining params parser reads its camelCase field set strictly.
        let backup = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"password\":\"pw\",\"backupRevision\":7,\"epochSetRevision\":3,\
             \"backupKeyId\":\"backup-key\"}}"
        ))
        .expect("params");
        let parsed = parse_key_backup_params(&backup).expect("key backup params");
        assert_eq!(parsed.password, "pw");
        assert_eq!(parsed.backup_revision, 7);
        assert_eq!(parsed.epoch_set_revision, 3);
        assert_eq!(parsed.backup_key_id, "backup-key");
        let backup_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"password\":\"pw\",\"backupRevisions\":7,\"epochSetRevision\":3,\
             \"backupKeyId\":\"backup-key\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_key_backup_params(&backup_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let recovery = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"recoveryPhrase\":\"abandon able\",\"recoveryRevision\":2,\
             \"epochSetRevision\":3,\"recoveryKeyId\":\"recovery-key\"}}"
        ))
        .expect("params");
        let parsed = parse_recovery_backup_params(&recovery).expect("recovery params");
        assert_eq!(parsed.recovery_revision, 2);
        assert_eq!(parsed.recovery_key_id, "recovery-key");
        assert_eq!(parsed.wordlist_id, None);
        let recovery_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"recoveryPhrase\":\"abandon able\",\"recoveryRevisionn\":2,\
             \"epochSetRevision\":3,\"recoveryKeyId\":\"recovery-key\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_recovery_backup_params(&recovery_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let dm_open = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"wire\":\"fscp1:AAAA\",\"viewerUserUuid\":\"{RECEIVER}\"}}"
        ))
        .expect("params");
        let parsed = parse_dm_open_params(&dm_open).expect("dm open params");
        assert_eq!(parsed.viewer_user_uuid, RECEIVER);
        assert!(!parsed.allow_unsigned_legacy);
        let dm_open_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"wire\":\"fscp1:AAAA\",\"viewerUserUuid\":\"{RECEIVER}\",\
             \"allowUnsignedLegacyy\":true}}"
        ))
        .expect("params");
        assert_eq!(
            parse_dm_open_params(&dm_open_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let organizer = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"revision\":4,\"state\":{{\"revision\":4}},\"updatedAt\":\"{CREATED_AT}\",\
             \"nowMs\":1700000000000}}"
        ))
        .expect("params");
        let parsed = parse_organizer_wire_params(&organizer).expect("organizer wire params");
        assert_eq!(parsed.revision, 4);
        assert_eq!(parsed.now_ms, 1_700_000_000_000);
        let organizer_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"revision\":4,\"state\":{{\"revision\":4}},\"updatedAt\":\"{CREATED_AT}\",\
             \"nowMS\":1700000000000}}"
        ))
        .expect("params");
        assert_eq!(
            parse_organizer_wire_params(&organizer_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let organizer_open = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"wire\":\"fscporg1:AAAA\",\"createdAtMs\":1700000000000,\
             \"clientUpdatedAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        let parsed = parse_organizer_open_params(&organizer_open).expect("organizer open params");
        assert_eq!(parsed.created_at_ms, 1_700_000_000_000);
        assert_eq!(parsed.client_updated_at, CREATED_AT);
        let organizer_open_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"wire\":\"fscporg1:AAAA\",\"createdAtMS\":1700000000000,\
             \"clientUpdatedAt\":\"{CREATED_AT}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_organizer_open_params(&organizer_open_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
    }

    #[test]
    fn the_orchestration_params_keep_their_defaults_and_allow_lists() {
        let resolve = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"accountPassword\":\"  pw  \"}}"
        ))
        .expect("params");
        let parsed = parse_resolve_material_params(&resolve).expect("resolve params");
        assert_eq!(parsed.owner_user_uuid, SENDER);
        assert_eq!(parsed.account_password.as_deref(), Some("pw"));
        assert!(!parsed.prefer_backup_over_local);
        assert!(!parsed.force_restore_from_backup_on_login);

        // A blank password means "cannot restore yet" and never reaches the orchestration as a secret.
        let blank = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"accountPassword\":\"   \"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_resolve_material_params(&blank)
                .expect("blank")
                .account_password,
            None
        );

        let resolve_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"preferBackupOverLocall\":true}}"
        ))
        .expect("params");
        assert_eq!(
            parse_resolve_material_params(&resolve_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let sync = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\"}}"
        ))
        .expect("params");
        let parsed = parse_sync_on_login_params(&sync).expect("sync params");
        assert!(parsed.auto_publish_on_mismatch);
        assert!(!parsed.prefer_backup_over_local);
        assert!(!parsed.force_restore_from_backup_on_login);
        assert!(!parsed.skip_key_backup_upload);
        assert!(!parsed.authoritative_overwrite);
        let sync_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"authoritativeOverwrites\":true}}"
        ))
        .expect("params");
        assert_eq!(
            parse_sync_on_login_params(&sync_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let ensure = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",
             \"accountPassword\":\"pw\"}}"
        ))
        .expect("params");
        let parsed = parse_ensure_key_backup_params(&ensure).expect("ensure params");
        assert_eq!(parsed.account_password.as_deref(), Some("pw"));
        assert!(!parsed.authoritative_overwrite);
        let ensure_authoritative = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",
             \"accountPassword\":\"pw\",\"authoritativeOverwrite\":true}}"
        ))
        .expect("params");
        assert!(
            parse_ensure_key_backup_params(&ensure_authoritative)
                .expect("authoritative")
                .authoritative_overwrite
        );
        let ensure_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",
             \"accountPasswords\":\"pw\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_ensure_key_backup_params(&ensure_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );

        let epoch = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",
             \"payload\":{{\"lastEpoch\":1}}}}"
        ))
        .expect("params");
        assert_eq!(
            parse_check_epoch_params(&epoch).expect("epoch payload"),
            &serde_json::json!({ "lastEpoch": 1 })
        );
        let epoch_missing = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\"}}"
        ))
        .expect("params");
        assert_eq!(
            parse_check_epoch_params(&epoch_missing).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let epoch_typo = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",
             \"payload\":{{\"lastEpoch\":1}},\"ownerUserUuidX\":1}}"
        ))
        .expect("params");
        assert_eq!(
            parse_check_epoch_params(&epoch_typo).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
    }

    #[test]
    fn every_entrypoint_rejects_an_unknown_field() {
        // Every fixture carries all required fields, so `InvalidParams` can only come from the
        // camelCase allow-list. Each entrypoint validates the allow-list before it touches the
        // sealed store, which keeps this on the host without IndexedDB.
        let store = format!("\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\"");
        let dm = format!(
            "{store},\"senderUserUuid\":\"{SENDER}\",\"receiverUserUuid\":\"{RECEIVER}\",\
             \"receiverAgreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\"messageBody\":\"hi\",\
             \"messageUuid\":\"{MESSAGE}\",\"messageKeyId\":\"{MESSAGE_KEY}\",\
             \"createdAt\":\"{CREATED_AT}\""
        );
        let group = format!(
            "{store},\"conversationUuid\":\"{GROUP_CONVERSATION}\",\
             \"senderUserUuid\":\"{SENDER}\",\"recipients\":[],\"messageBody\":\"hi\",\
             \"messageUuid\":\"{MESSAGE}\",\"messageKeyId\":\"{MESSAGE_KEY}\",\
             \"createdAt\":\"{CREATED_AT}\""
        );
        let organizer = format!(
            "{store},\"revision\":1,\"state\":{{}},\"updatedAt\":\"{CREATED_AT}\",\
             \"nowMs\":1700000000000"
        );
        let cases: Vec<(&str, String)> = vec![
            ("profile_load", format!("{{{store}}}")),
            (
                "profile_persist",
                format!("{{{store},\"recordJson\":\"{{}}\"}}"),
            ),
            ("profile_clear", format!("{{{store}}}")),
            ("profile_clear_all", format!("{{{store}}}")),
            (
                "create_key_backup",
                format!(
                    "{{{store},\"password\":\"pw\",\"backupRevision\":1,\
                     \"epochSetRevision\":1,\"backupKeyId\":\"k\"}}"
                ),
            ),
            (
                "restore_key_backup",
                format!("{{{store},\"payloadJson\":\"{{}}\",\"password\":\"pw\"}}"),
            ),
            ("bootstrap_plaintext", format!("{{{store}}}")),
            (
                "create_recovery_backup",
                format!(
                    "{{{store},\"recoveryPhrase\":\"abandon able\",\
                     \"recoveryRevision\":1,\"epochSetRevision\":1,\"recoveryKeyId\":\"k\"}}"
                ),
            ),
            (
                "restore_recovery_backup",
                format!(
                    "{{{store},\"payloadJson\":\"{{}}\",\
                     \"recoveryPhrase\":\"abandon able\"}}"
                ),
            ),
            ("build_dm", format!("{{{dm}}}")),
            (
                "open_dm_unpinned",
                format!("{{{store},\"wire\":\"fscp1:AAAA\",\"viewerUserUuid\":\"{RECEIVER}\"}}"),
            ),
            ("build_group", format!("{{{group}}}")),
            (
                "open_group",
                format!("{{{store},\"wire\":\"fscpg1:AAAA\",\"viewerUserUuid\":\"{RECEIVER}\"}}"),
            ),
            ("build_organizer", format!("{{{organizer}}}")),
            (
                "open_organizer",
                format!(
                    "{{{store},\"wire\":\"fscporg1:AAAA\",\"createdAtMs\":1700000000000,\
                     \"clientUpdatedAt\":\"{CREATED_AT}\"}}"
                ),
            ),
        ];

        let with_extra = |body: &str| format!("{},\"extra\":1}}", &body[..body.len() - 1]);

        macro_rules! rejects {
            ($call:expr) => {{
                assert_eq!(
                    block_on($call).err(),
                    Some(FscpFacadeErrorCode::InvalidParams),
                    stringify!($call)
                );
            }};
        }
        for (name, body) in &cases {
            let raw = with_extra(body);
            match *name {
                "profile_load" => rejects!(profile_load_params(&raw)),
                "profile_persist" => rejects!(profile_persist_params(&raw)),
                "profile_clear" => rejects!(profile_clear_params(&raw)),
                "profile_clear_all" => rejects!(profile_clear_all_params(&raw)),
                "create_key_backup" => rejects!(create_key_backup_params(&raw)),
                "restore_key_backup" => rejects!(restore_key_backup_params(&raw)),
                "bootstrap_plaintext" => rejects!(bootstrap_plaintext_params(&raw)),
                "create_recovery_backup" => rejects!(create_recovery_backup_params(&raw)),
                "restore_recovery_backup" => rejects!(restore_recovery_backup_params(&raw)),
                "build_dm" => rejects!(build_dm_params(&raw)),
                "open_dm_unpinned" => rejects!(open_dm_unpinned_params(&raw)),
                "build_group" => rejects!(build_group_params(&raw)),
                "open_group" => rejects!(open_group_params(&raw)),
                "build_organizer" => rejects!(build_organizer_params(&raw)),
                "open_organizer" => rejects!(open_organizer_params(&raw)),
                other => panic!("unhandled entrypoint {other}"),
            }
        }
    }

    #[test]
    fn the_builders_bind_the_sender_to_the_stored_owner() {
        let material = material(218);
        let foreign_dm = format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"senderUserUuid\":\"{RECEIVER}\",\"receiverUserUuid\":\"{SENDER}\",\
             \"receiverAgreementPublicKeyBase64Url\":\"{DH_PUBLIC}\",\"messageBody\":\"hi\",\
             \"messageUuid\":\"{MESSAGE}\",\"messageKeyId\":\"{MESSAGE_KEY}\",\
             \"createdAt\":\"{CREATED_AT}\"}}"
        );
        // The check runs before the store opens, so the host can exercise the public entrypoint.
        assert_eq!(
            block_on(build_dm_params(&foreign_dm)).err(),
            Some(FscpFacadeErrorCode::InvalidBuildInput)
        );

        let group_params = GroupWireParams {
            conversation_uuid: GROUP_CONVERSATION,
            sender_user_uuid: RECEIVER,
            recipients: Vec::new(),
            message_body: Some("group hello"),
            message_payload: None,
            message_uuid: MESSAGE,
            message_key_id: MESSAGE_KEY,
            created_at: CREATED_AT,
        };
        assert_eq!(
            build_group_wire(&mut CounterRng(22), SENDER, &material, &group_params).err(),
            Some(FscpFacadeErrorCode::InvalidBuildInput)
        );
    }

    #[test]
    fn the_public_restore_entrypoints_refuse_a_foreign_owner() {
        let profile = material(216);
        let key_params = KeyBackupParams {
            password: "correct horse battery",
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "88888888-8888-4888-8888-888888888888",
            kdf: None,
        };
        let key_payload =
            sealed_key_backup_json(SENDER, &key_params, &profile, &mut CounterRng(19))
                .expect("sealed backup");
        let restore_key = format!(
            "{{\"ownerUserUuid\":\"{RECEIVER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"payloadJson\":{},\"password\":\"correct horse battery\"}}",
            serde_json::to_string(&key_payload).expect("payload string")
        );
        // The owner check runs before the store is opened, so the host can exercise the public
        // entrypoint itself; a foreign payload must never reach a write.
        assert_eq!(
            block_on(restore_key_backup_params(&restore_key)).err(),
            Some(FscpFacadeErrorCode::BackupOwnerMismatch)
        );

        let phrase = recovery_phrase_from_rng(&mut CounterRng(20)).expect("phrase");
        let recovery_params = RecoveryBackupParams {
            recovery_phrase: &phrase,
            recovery_revision: 1,
            epoch_set_revision: 1,
            recovery_key_id: "99999999-9999-4999-8999-999999999999",
            wordlist_id: None,
            words_count: None,
            kdf: None,
        };
        let recovery_payload =
            sealed_recovery_backup_json(SENDER, &recovery_params, &profile, &mut CounterRng(21))
                .expect("sealed recovery backup");
        let restore_recovery = format!(
            "{{\"ownerUserUuid\":\"{RECEIVER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"payloadJson\":{},\"recoveryPhrase\":\"{phrase}\"}}",
            serde_json::to_string(&recovery_payload).expect("payload string")
        );
        assert_eq!(
            block_on(restore_recovery_backup_params(&restore_recovery)).err(),
            Some(FscpFacadeErrorCode::BackupOwnerMismatch)
        );
    }

    // ── Transport-bound orchestration (ABI 4) ───────────────────────────────

    /// Host double of the transport seam: answers by operation, remembers every request.
    ///
    /// `putMyE2ePublicKey` publishes the key it receives, so the follow-up peer read of the
    /// ensure returns what this device just wrote — the exchange a real shell performs.
    struct ScriptedHost {
        state: RefCell<ScriptedState>,
        requests: RefCell<Vec<Value>>,
    }

    struct ScriptedState {
        e2e_state: Value,
        backup: Option<Value>,
        backup_put_status: u16,
        peer_key: Option<String>,
        device_uuid: String,
        epoch_body: Value,
    }

    impl ScriptedHost {
        fn new(e2e_state: Value) -> Self {
            Self {
                state: RefCell::new(ScriptedState {
                    e2e_state,
                    backup: None,
                    backup_put_status: 200,
                    peer_key: None,
                    device_uuid: DEVICE_UUID.to_owned(),
                    epoch_body: serde_json::json!({
                        "currentEpoch": 1,
                        "currentSequence": 2,
                        "reUnlockRequired": false,
                    }),
                }),
                requests: RefCell::new(Vec::new()),
            }
        }

        fn with_backup(self, backup: Value) -> Self {
            self.state.borrow_mut().backup = Some(backup);
            self
        }

        fn with_peer_key(self, key: String) -> Self {
            self.state.borrow_mut().peer_key = Some(key);
            self
        }

        fn with_backup_put_status(self, status: u16) -> Self {
            self.state.borrow_mut().backup_put_status = status;
            self
        }

        fn ops(&self) -> Vec<String> {
            self.requests
                .borrow()
                .iter()
                .filter_map(|request| request["op"].as_str().map(str::to_owned))
                .collect()
        }

        fn requests_json(&self) -> String {
            serde_json::to_string(&*self.requests.borrow()).expect("request log")
        }
    }

    impl JsTransport for ScriptedHost {
        async fn send(&self, request_json: String) -> String {
            let request: Value = serde_json::from_str(&request_json).expect("request envelope");
            let op = request["op"].as_str().expect("op").to_owned();
            self.requests.borrow_mut().push(request.clone());
            let mut state = self.state.borrow_mut();
            match op.as_str() {
                "getE2eState" => ok_envelope(state.e2e_state.clone()),
                "getKeyBackup" => match state.backup.clone() {
                    Some(body) => ok_envelope(body),
                    None => status_envelope(404),
                },
                "tryGetUserE2ePublicKey" => match state.peer_key.clone() {
                    Some(key) => ok_envelope(serde_json::json!({ "publicKeyBase64": key })),
                    None => status_envelope(404),
                },
                "putMyE2ePublicKey" => {
                    state.peer_key = request["payload"]["publicKeyBase64"]
                        .as_str()
                        .map(str::to_owned);
                    let device_uuid = state.device_uuid.clone();
                    ok_envelope(serde_json::json!({ "deviceUuid": device_uuid }))
                }
                "putKeyBackup" => {
                    if state.backup_put_status == 200 {
                        ok_envelope(serde_json::json!({}))
                    } else {
                        status_envelope(state.backup_put_status)
                    }
                }
                "checkEpoch" => ok_envelope(state.epoch_body.clone()),
                other => panic!("unexpected transport operation {other}"),
            }
        }
    }

    /// Response envelope of a successful exchange.
    fn ok_envelope(body: Value) -> String {
        serde_json::json!({ "ok": true, "body": body }).to_string()
    }

    /// Response envelope of a `404`-class answer.
    fn status_envelope(status: u16) -> String {
        serde_json::json!({ "ok": false, "error": { "status": status } }).to_string()
    }

    /// Timer double of the orchestration tests: the retry backoff completes at once.
    struct NoSleep;

    impl Sleeper for NoSleep {
        async fn sleep(&self, _duration_ms: u64) {}
    }

    /// Wall clock double: a fixed reading, so the shared budget never expires.
    struct TestClock;

    impl Clock for TestClock {
        fn now_ms(&self) -> u64 {
            1_000_000
        }
    }

    /// Deterministic entropy for the identity creation and the retry jitter.
    struct TestRng(u64);

    impl Rng for TestRng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
    }

    /// A resolve of a brand-new account: `not_initialized`, no backup, no published key.
    fn fresh_resolve_params(password: Option<&str>) -> ResolveMaterialParams {
        ResolveMaterialParams {
            // A padded, uppercase owner proves the orchestration normalises it.
            owner_user_uuid: format!("  {}  ", SENDER.to_uppercase()),
            profile_id: PROFILE_ID.to_owned(),
            account_password: password.map(str::to_owned),
            prefer_backup_over_local: false,
            force_restore_from_backup_on_login: false,
        }
    }

    #[test]
    fn a_missing_transport_fails_closed_before_params_or_store() {
        // An invalid params object still yields code 33: the seam check is the first statement of
        // every entry, so nothing is parsed, opened or sent without a host.
        let failures = [
            block_on(resolve_material_params("{}")).err(),
            block_on(sync_on_login_params("{}")).err(),
            block_on(ensure_key_backup_params("{}")).err(),
            block_on(check_epoch_params("{}")).err(),
        ];
        for failure in failures {
            assert_eq!(failure, Some(FscpFacadeErrorCode::TransportNotConfigured));
        }
    }

    #[test]
    fn the_resolve_entry_projects_the_material_without_secrets() {
        let host = ScriptedHost::new(serde_json::json!({ "state": "not_initialized" }));
        let api = WebE2eApi::new(host);
        let mut store = MemoryStore::new();
        let input = fresh_resolve_params(None);

        let json = block_on(resolve_material_json(
            &mut store,
            &api,
            &TestClock,
            &NoSleep,
            &mut TestRng(11),
            &input,
        ))
        .expect("resolve");
        let value: Value = serde_json::from_str(&json).expect("projection json");

        assert_eq!(value["status"], "ready");
        assert_eq!(value["hasLocalMaterial"], true);
        assert_eq!(value["deviceKeyId"], DEVICE_UUID);
        assert_eq!(value["keyEpochId"], BOOTSTRAP_KEY_EPOCH_ID.to_string());
        assert_eq!(
            value["read"],
            serde_json::json!({ "e2eState": true, "backup": true })
        );
        assert!(value.get("reason").is_none());
        assert!(value.get("failureClass").is_none());

        // The orchestration published the new identity, so the request sequence is its own.
        assert_eq!(
            api.transport().ops(),
            [
                "getE2eState",
                "tryGetUserE2ePublicKey",
                "getKeyBackup",
                "putMyE2ePublicKey",
            ]
        );

        // The stored profile is the one the projection describes, and no private half leaks.
        let record = store
            .records
            .borrow()
            .get(SENDER)
            .cloned()
            .expect("stored profile");
        let stored = local_material_from_profile_record(&record).expect("stored material");
        assert_eq!(
            value["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&stored)
        );
        assert_eq!(
            value["signingPublicKeyBase64Url"],
            signing_public_base64_url(&stored)
        );
        assert_no_profile_secrets(&json, &record);
        assert_no_profile_secrets(&api.transport().requests_json(), &record);
    }

    #[test]
    fn a_wrong_password_backup_is_a_soft_result() {
        // A well-formed backup of another password: the AEAD tag fails, which is the one case that
        // justifies asking the password again — a status, never a panic.
        let profile = material(217);
        let payload = create_key_backup(
            &mut CounterRng(23),
            &CreateKeyBackupParams {
                user_uuid: SENDER,
                password: "correct horse battery",
                plaintext: &bootstrap_plaintext_from_local_material(&profile),
                backup_revision: 3,
                epoch_set_revision: 1,
                backup_key_id: "88888888-8888-4888-8888-888888888888",
                kdf: Some(KdfOverrides {
                    memory_kib: Some(256),
                    iterations: Some(1),
                }),
            },
        )
        .expect("sealed backup");
        let backup = serde_json::to_value(&payload).expect("payload value");

        let host = ScriptedHost::new(serde_json::json!({ "state": "ready" })).with_backup(backup);
        let api = WebE2eApi::new(host);
        let mut store = MemoryStore::new();
        let input = fresh_resolve_params(Some("wrong password"));

        let json = block_on(resolve_material_json(
            &mut store,
            &api,
            &TestClock,
            &NoSleep,
            &mut TestRng(12),
            &input,
        ))
        .expect("a wrong password is a soft result");
        let value: Value = serde_json::from_str(&json).expect("projection json");

        assert_eq!(value["status"], "wrong_password");
        assert_eq!(value["failureClass"], "wrong_password");
        assert_eq!(value["hasLocalMaterial"], false);
        assert!(value.get("deviceKeyId").is_none());
        assert_eq!(
            value["read"],
            serde_json::json!({ "e2eState": true, "backup": true })
        );
        assert_eq!(value["backupRevision"], 3);
        // Nothing was stored and the backup was read exactly once.
        assert_eq!(store.len(), 0);
        assert_eq!(
            api.transport().ops(),
            ["getE2eState", "tryGetUserE2ePublicKey", "getKeyBackup"]
        );
    }

    #[test]
    fn the_sync_entry_uploads_the_backup_without_leaking_material() {
        let host = ScriptedHost::new(serde_json::json!({ "state": "not_initialized" }));
        let api = WebE2eApi::new(host);
        let mut store = MemoryStore::new();
        let input = SyncOnLoginParams {
            owner_user_uuid: SENDER.to_owned(),
            profile_id: PROFILE_ID.to_owned(),
            account_password: Some("correct horse battery".to_owned()),
            auto_publish_on_mismatch: true,
            prefer_backup_over_local: false,
            force_restore_from_backup_on_login: false,
            skip_key_backup_upload: false,
            authoritative_overwrite: true,
        };

        let json = block_on(sync_on_login_json(
            &mut store,
            &api,
            &TestClock,
            &NoSleep,
            &mut TestRng(13),
            &input,
        ))
        .expect("sync");
        let value: Value = serde_json::from_str(&json).expect("sync json");

        assert_eq!(value["bootstrap"]["status"], "ready");
        assert_eq!(value["bootstrap"]["hasLocalMaterial"], true);
        assert_eq!(value["bootstrap"]["deviceKeyId"], DEVICE_UUID);
        assert_eq!(value["backupUploaded"], true);
        assert!(value.get("skipReason").is_none());
        // The sync returns no read snapshot, so the projection carries no `read` flags.
        assert!(value["bootstrap"].get("read").is_none());

        // The resolve published, the ensure read the peer key back and wrote the backup.
        assert_eq!(
            api.transport().ops(),
            [
                "getE2eState",
                "tryGetUserE2ePublicKey",
                "getKeyBackup",
                "putMyE2ePublicKey",
                "tryGetUserE2ePublicKey",
                "putKeyBackup",
            ]
        );

        let record = store
            .records
            .borrow()
            .get(SENDER)
            .cloned()
            .expect("stored profile");
        assert_no_profile_secrets(&json, &record);
        assert_no_profile_secrets(&api.transport().requests_json(), &record);
    }

    #[test]
    fn the_sync_entry_folds_a_host_garbage_answer_into_the_seam_code() {
        struct GarbageHost;

        impl JsTransport for GarbageHost {
            async fn send(&self, _request_json: String) -> String {
                "not json".to_owned()
            }
        }

        let api = WebE2eApi::new(GarbageHost);
        let mut store = MemoryStore::new();
        let input = SyncOnLoginParams {
            owner_user_uuid: SENDER.to_owned(),
            profile_id: PROFILE_ID.to_owned(),
            account_password: None,
            auto_publish_on_mismatch: true,
            prefer_backup_over_local: false,
            force_restore_from_backup_on_login: false,
            skip_key_backup_upload: false,
            authoritative_overwrite: false,
        };

        assert_eq!(
            block_on(sync_on_login_json(
                &mut store,
                &api,
                &TestClock,
                &NoSleep,
                &mut TestRng(15),
                &input,
            ))
            .err(),
            Some(FscpFacadeErrorCode::TransportResponseInvalid)
        );
    }

    #[test]
    fn the_ensure_entry_reports_the_upload_outcome() {
        let profile = material(218);
        let mut store = MemoryStore::new();
        block_on(store.set_profile(SENDER, &record_for(&profile, Some(DEVICE_UUID))))
            .expect("stored profile");
        let host = ScriptedHost::new(serde_json::json!({ "state": "ready" }))
            .with_peer_key(agreement_public_key_base64_url(&profile));
        let api = WebE2eApi::new(host);
        let input = EnsureKeyBackupParams {
            owner_user_uuid: format!("  {}  ", SENDER.to_uppercase()),
            profile_id: PROFILE_ID.to_owned(),
            account_password: Some("correct horse battery".to_owned()),
            authoritative_overwrite: true,
        };

        let json = block_on(ensure_key_backup_json(
            &store,
            &api,
            &TestClock,
            &NoSleep,
            &mut TestRng(14),
            &input,
        ))
        .expect("ensure");
        assert_eq!(json, "{\"uploaded\":true}");
        assert_eq!(
            api.transport().ops(),
            [
                "getE2eState",
                "getKeyBackup",
                "tryGetUserE2ePublicKey",
                "putKeyBackup",
            ]
        );

        let record = record_for(&profile, Some(DEVICE_UUID));
        let requests = api.transport().requests_json();
        assert!(requests.contains("epochIdentityPublicKeys"), "{requests}");
        assert_no_profile_secrets(&requests, &record);
        assert_no_profile_secrets(&json, &record);
    }

    #[test]
    fn the_ensure_entry_reports_a_conflict_as_a_skip() {
        let profile = material(219);
        let mut store = MemoryStore::new();
        block_on(store.set_profile(SENDER, &record_for(&profile, Some(DEVICE_UUID))))
            .expect("stored profile");
        let host = ScriptedHost::new(serde_json::json!({ "state": "ready" }))
            .with_peer_key(agreement_public_key_base64_url(&profile))
            .with_backup_put_status(409);
        let api = WebE2eApi::new(host);
        let input = EnsureKeyBackupParams {
            owner_user_uuid: SENDER.to_owned(),
            profile_id: PROFILE_ID.to_owned(),
            account_password: Some("correct horse battery".to_owned()),
            authoritative_overwrite: true,
        };

        let json = block_on(ensure_key_backup_json(
            &store,
            &api,
            &TestClock,
            &NoSleep,
            &mut TestRng(16),
            &input,
        ))
        .expect("ensure");
        assert_eq!(json, "{\"uploaded\":false,\"skipReason\":\"conflict\"}");
    }

    #[test]
    fn the_ensure_entry_reports_a_transport_fault_as_a_hard_failure() {
        struct FailingHost;

        impl JsTransport for FailingHost {
            async fn send(&self, _request_json: String) -> String {
                serde_json::json!({ "ok": false, "error": "network" }).to_string()
            }
        }

        let profile = material(220);
        let mut store = MemoryStore::new();
        block_on(store.set_profile(SENDER, &record_for(&profile, Some(DEVICE_UUID))))
            .expect("stored profile");
        let api = WebE2eApi::new(FailingHost);
        let input = EnsureKeyBackupParams {
            owner_user_uuid: SENDER.to_owned(),
            profile_id: PROFILE_ID.to_owned(),
            account_password: Some("correct horse battery".to_owned()),
            authoritative_overwrite: true,
        };

        // The TS entry rejects its promise on a transport fault; the facade keeps that contract
        // instead of reporting a soft skip.
        assert_eq!(
            block_on(ensure_key_backup_json(
                &store,
                &api,
                &TestClock,
                &NoSleep,
                &mut TestRng(17),
                &input,
            ))
            .err(),
            Some(FscpFacadeErrorCode::OrchestrationFailed)
        );
    }

    #[test]
    fn the_epoch_check_entry_returns_the_answer_envelope() {
        let host = ScriptedHost::new(serde_json::json!({ "state": "ready" }));
        let api = WebE2eApi::new(host);
        let body = block_on(check_epoch_json(
            &api,
            &serde_json::json!({ "lastEpoch": 1 }),
        ))
        .expect("epoch answer");
        assert_eq!(
            serde_json::from_str::<Value>(&body).expect("envelope"),
            serde_json::json!({
                "ok": true,
                "body": {
                    "currentEpoch": 1,
                    "currentSequence": 2,
                    "reUnlockRequired": false,
                },
            })
        );
        assert_eq!(api.transport().ops(), ["checkEpoch"]);
        assert_eq!(
            api.transport().requests.borrow()[0]["payload"],
            serde_json::json!({ "lastEpoch": 1 })
        );

        // A transport failure is reported with the host envelope instead of being thrown: the
        // caller treats "unknown" as a reason to skip the check.
        struct NetworkHost;

        impl JsTransport for NetworkHost {
            async fn send(&self, _request_json: String) -> String {
                serde_json::json!({ "ok": false, "error": "network" }).to_string()
            }
        }

        let failing = WebE2eApi::new(NetworkHost);
        let body =
            block_on(check_epoch_json(&failing, &serde_json::json!({}))).expect("failure envelope");
        assert_eq!(
            serde_json::from_str::<Value>(&body).expect("envelope"),
            serde_json::json!({ "ok": false, "error": "network" })
        );

        // Every transport class keeps its own name in the answer envelope.
        struct ClassHost(&'static str);

        impl JsTransport for ClassHost {
            async fn send(&self, _request_json: String) -> String {
                serde_json::json!({ "ok": false, "error": self.0 }).to_string()
            }
        }

        for class in ["deadline", "protocol"] {
            let host = WebE2eApi::new(ClassHost(class));
            let body =
                block_on(check_epoch_json(&host, &serde_json::json!({}))).expect("class envelope");
            assert_eq!(
                serde_json::from_str::<Value>(&body).expect("envelope"),
                serde_json::json!({ "ok": false, "error": class })
            );
        }

        struct StatusHost;

        impl JsTransport for StatusHost {
            async fn send(&self, _request_json: String) -> String {
                serde_json::json!({ "ok": false, "error": { "status": 503 } }).to_string()
            }
        }

        let status = WebE2eApi::new(StatusHost);
        let body =
            block_on(check_epoch_json(&status, &serde_json::json!({}))).expect("status envelope");
        assert_eq!(
            serde_json::from_str::<Value>(&body).expect("envelope"),
            serde_json::json!({ "ok": false, "error": { "status": 503 } })
        );

        // A host answer that is not the envelope is the seam code, not a status.
        struct GarbageHost;

        impl JsTransport for GarbageHost {
            async fn send(&self, _request_json: String) -> String {
                "not json".to_owned()
            }
        }

        let garbage = WebE2eApi::new(GarbageHost);
        assert_eq!(
            block_on(check_epoch_json(&garbage, &serde_json::json!({}))).err(),
            Some(FscpFacadeErrorCode::TransportResponseInvalid)
        );
    }

    #[test]
    fn a_v1_backup_kdf_override_cannot_drop_below_the_production_floor() {
        // Defaults remain optional: an absent kdf keeps the built-in production costs.
        let absent = params_object("{}").expect("params");
        assert_eq!(parse_kdf(&absent).expect("kdf"), None);
        let null = params_object("{\"kdf\":null}").expect("params");
        assert_eq!(parse_kdf(&null).expect("kdf"), None);

        // At the floor both overrides are accepted; below it the parser refuses the request.
        let at_floor =
            params_object("{\"kdf\":{\"memoryKiB\":65536,\"iterations\":3}}").expect("params");
        let parsed = parse_kdf(&at_floor).expect("kdf").expect("present");
        assert_eq!(parsed.memory_kib, Some(65536));
        assert_eq!(parsed.iterations, Some(3));
        for weak in [
            "{\"kdf\":{\"memoryKiB\":8,\"iterations\":1}}",
            "{\"kdf\":{\"memoryKiB\":65535}}",
            "{\"kdf\":{\"iterations\":2}}",
            "{\"kdf\":{\"memoryKiB\":0}}",
            "{\"kdf\":{\"iterations\":0}}",
        ] {
            let map = params_object(weak).expect("params");
            assert_eq!(
                parse_kdf(&map).err(),
                Some(FscpFacadeErrorCode::InvalidParams),
                "weak password kdf override must be refused: {weak}"
            );
        }

        // Recovery backups keep their stricter pass floor: 3 passes pass the password parser but
        // are refused for a recovery backup, and the full recovery params parser enforces it too.
        let recovery_short = params_object("{\"kdf\":{\"iterations\":3}}").expect("params");
        assert!(parse_kdf(&recovery_short).is_ok());
        assert_eq!(
            parse_kdf_with_min_iterations(&recovery_short, KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS)
                .err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let recovery = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"recoveryPhrase\":\"abandon able\",\"recoveryRevision\":2,\
             \"epochSetRevision\":3,\"recoveryKeyId\":\"recovery-key\",\
             \"kdf\":{{\"iterations\":3}}}}"
        ))
        .expect("params");
        assert_eq!(
            parse_recovery_backup_params(&recovery).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
        let recovery_ok = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"recoveryPhrase\":\"abandon able\",\"recoveryRevision\":2,\
             \"epochSetRevision\":3,\"recoveryKeyId\":\"recovery-key\",\
             \"kdf\":{{\"iterations\":4}}}}"
        ))
        .expect("params");
        let parsed = parse_recovery_backup_params(&recovery_ok).expect("recovery params");
        assert_eq!(parsed.kdf.and_then(|kdf| kdf.iterations), Some(4));

        // The password backup params parser refuses a weak override end to end.
        let weak_backup = params_object(&format!(
            "{{\"ownerUserUuid\":\"{SENDER}\",\"profileId\":\"{PROFILE_ID}\",\
             \"password\":\"pw\",\"backupRevision\":7,\"epochSetRevision\":3,\
             \"backupKeyId\":\"backup-key\",\"kdf\":{{\"memoryKiB\":8,\"iterations\":1}}}}"
        ))
        .expect("params");
        assert_eq!(
            parse_key_backup_params(&weak_backup).err(),
            Some(FscpFacadeErrorCode::InvalidParams)
        );
    }
}
