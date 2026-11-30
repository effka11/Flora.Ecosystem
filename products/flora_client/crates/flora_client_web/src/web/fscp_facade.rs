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
//!
//! # ABI rules
//!
//! - **Key material travels only JS→wasm.** [`fscp_import_session_state`] accepts the serialized
//!   `FscpProfileRecord` the host has already unsealed; no call returns key bytes, a key field or a
//!   state blob to JavaScript. The handle is a wasm-bindgen pointer with methods and no getters, and
//!   its `Debug` is redacted. [`FscpSessionState::persist_session_state`] serializes the record
//!   inside Rust, seals it through [`WebFscpKeyStorage`] (a non-extractable AES-256-GCM DEK that
//!   never leaves WebCrypto) and hands the JS callback the sealed `ClientStateEnvelope` only.
//! - **Errors are stable numbers.** Every fallible export maps its failure onto a
//!   [`FscpFacadeErrorCode`] discriminant and throws it as a JS number, so no Rust, libsodium or
//!   localised message crosses the boundary and the caller can branch on the code.
//! - **No crypto here.** Wire assembly, decryption, signature verification, RKE unwrap and the
//!   safety-number hash stay in `fscp-client` / `fscp-crypto`; this module routes bytes, injects the
//!   platform entropy source and maps categories. The at-rest AEAD is the adapter's in
//!   [`super::state`], and the key is a `CryptoKey` handle this module never inspects.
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
//! Two web-surface constraints shape the module:
//!
//! - **No preview surface.** A web device publishes `previewKey: null` and receives a generic
//!   push (`fscp_v2.md` §14, D28/D39), so this module exposes no preview entry and stores no
//!   preview key. `tools/fscp_harness/goldens/device_bundle_v2.json` is the wire form the web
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

use flora_client_fscp::{FscpLocalMaterial, FscpProfileRecord, normalize_owner};
use flora_client_state::ClientStateEnvelope;
#[cfg(feature = "fcs2")]
use fscp_client::v2::{
    SafetyNumberError, SafetyNumberIdentityV2, SafetyNumberV2, safety_number_v2,
};
use fscp_client::{
    BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams, EnvelopeBuildError,
    FscpDecryptFailureCategory, FscpWireClock, SafetyNumberInputV1, build_fscp_wire_envelope,
    compute_safety_number_v1, decode_agreement_public_key_bytes,
    decrypt_fscp_wire_envelope_detailed, local_material_from_profile_record,
};
use fscp_crypto::base64url;
use fscp_crypto::random::SecureRandom;
use uuid::Uuid;
use wasm_bindgen::JsValue;

use super::fscp::{WebFscpKeyStorage, WebFscpStorageError, WebSecureRandom};

/// ABI version of the FSCP JS facade.
///
/// Bumped whenever an export changes shape incompatibly; the TS wrappers
/// (`packages/flora_client_core/src/fscp/wasm.ts`) pin the same number and refuse to load a
/// module that reports anything else.
///
/// v2 adds the send path, sealed persistence, the gated read and the replay-gate handle, and
/// extends the frozen code table to 21.
pub const FSCP_FACADE_ABI_VERSION: u32 = 2;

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
/// wire it signs is reproducible from the same arguments.
#[derive(Clone)]
struct DmEnvelopeInput<'a> {
    sender_user_uuid: &'a str,
    receiver_user_uuid: &'a str,
    receiver_agreement_public_key_base64_url: &'a str,
    body: &'a str,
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
            message_body: Some(input.body.to_owned()),
            message_payload: None,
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
        self.seal_profile_record(owner_norm, record)
            .await
            .map_err(|error| storage_code(&error))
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
                body,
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

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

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
        assert_eq!(fscp_abi_version(), 2);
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
        let mut actual: Vec<&str> = code
            .match_indices("pub fn fscp_")
            .map(|(at, _)| {
                let rest = &code[at + "pub fn ".len()..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .expect("fn name end");
                &rest[..end]
            })
            .collect();
        actual.sort_unstable();
        // The source set is feature-independent; the `fcs2` entry must carry its gate, which the
        // window check below proves for the profile that does not compile it.
        let mut expected = vec![
            "fscp_abi_version",
            "fscp_import_session_state",
            "fscp_open_dm_envelope",
            "fscp_replay_gate_new",
            "fscp_safety_number",
            "fscp_safety_number_v2",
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
            body: "golden",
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
                body: "sent by the facade",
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
            body: "body",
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
}
