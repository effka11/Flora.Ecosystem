#![forbid(unsafe_code)]
//! Wasm FSCP facade, slice 1: opaque session state and the read/decrypt path.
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
//! | [`fscp_open_dm_envelope`] | function | one-shot open from a serialized state |
//! | [`fscp_safety_number`] | function | safety number v1 (lowercase hex) |
//!
//! # ABI rules
//!
//! - **Key material travels only JS→wasm.** [`fscp_import_session_state`] accepts the serialized
//!   `FscpProfileRecord` the host has already unsealed for the read path; no ABI v1 call returns key
//!   bytes, a key field or a state blob to JavaScript. The handle is a wasm-bindgen pointer with no
//!   getters and a redacted `Debug`. **Persistence is not part of ABI v1:** slice 2 adds a sealed
//!   `persistSessionState` writer whose JS callback receives only ciphertext, so the record never
//!   crosses back in plaintext.
//! - **Errors are stable numbers.** Every fallible export maps its failure onto a
//!   [`FscpFacadeErrorCode`] discriminant and throws it as a JS number, so no Rust, libsodium or
//!   localised message crosses the boundary and the caller can branch on the code.
//! - **No crypto here.** Decryption, signature verification, RKE unwrap and the safety-number hash
//!   stay in `fscp-client` / `fscp-crypto`; this module only routes bytes and maps categories.
//!
//! Sending, backup/device flows, key material lifecycle and app wiring are later slices: the read
//! path is stateless (v1 DM decryption mutates no ratchet state).

use std::fmt;

use flora_client_fscp::{FscpLocalMaterial, FscpProfileRecord};
use fscp_client::{
    DecryptFscpWireEnvelopeParams, FscpDecryptFailureCategory, SafetyNumberInputV1,
    compute_safety_number_v1, decrypt_fscp_wire_envelope_detailed,
    local_material_from_profile_record,
};
use fscp_crypto::base64url;
use wasm_bindgen::JsValue;

/// ABI version of the FSCP JS facade.
///
/// Bumped whenever an export changes shape incompatibly; the TS wrappers
/// (`packages/flora_client_core/src/fscp/wasm.ts`) pin the same number and refuse to load a
/// module that reports anything else.
pub const FSCP_FACADE_ABI_VERSION: u32 = 1;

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
    /// Reserved for the slice 2 sealed persistence writer: the state could not be serialized.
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
}

impl FscpFacadeErrorCode {
    /// The numeric value thrown across the wasm boundary.
    #[must_use]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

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

/// Parse the serialized state into device material.
fn parse_session_state(serialized: &str) -> Result<FscpLocalMaterial, FscpFacadeErrorCode> {
    let record: FscpProfileRecord =
        serde_json::from_str(serialized).map_err(|_| FscpFacadeErrorCode::InvalidSessionState)?;
    local_material_from_profile_record(&record)
        .map_err(|_| FscpFacadeErrorCode::InvalidSessionState)
}

/// Open one DM envelope and verify the sender context.
fn open_dm(
    material: &FscpLocalMaterial,
    wire: &str,
    viewer_user_uuid: &str,
    expected_sender_user_uuid: &str,
    expected_sender_device_uuid: Option<&str>,
    allow_unsigned_legacy: bool,
) -> Result<String, FscpFacadeErrorCode> {
    let opened = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
        allow_unsigned_legacy,
    })
    .map_err(|error| decrypt_code(error.category()))?;

    let envelope = &opened.envelope;
    if !same_principal(&envelope.sender_user_uuid, expected_sender_user_uuid) {
        return Err(FscpFacadeErrorCode::SenderMismatch);
    }
    if let Some(expected_device) = expected_sender_device_uuid
        && !same_principal(&envelope.sender_device_uuid, expected_device)
    {
        return Err(FscpFacadeErrorCode::SenderMismatch);
    }

    serde_json::to_string(&opened.plaintext).map_err(|_| FscpFacadeErrorCode::MalformedPlaintext)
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

/// In-memory FSCP session state imported from its opaque serialized form.
///
/// The handle holds zeroizing key material inside Rust; JavaScript receives a wasm-bindgen pointer
/// with one method and no fields. Key material travels only from the host into wasm; ABI v1 never
/// serializes the state back (persistence is slice 2, sealed).
#[cfg_attr(feature = "bindings", wasm_bindgen::prelude::wasm_bindgen)]
pub struct FscpSessionState {
    material: FscpLocalMaterial,
}

impl fmt::Debug for FscpSessionState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FscpSessionState(<redacted>)")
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
            wire,
            viewer_user_uuid,
            expected_sender_user_uuid,
            expected_sender_device_uuid.as_deref(),
            allow_unsigned_legacy,
        )
        .map_err(js_error)
    }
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
    parse_session_state(serialized)
        .map(|material| FscpSessionState { material })
        .map_err(js_error)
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
    let material = parse_session_state(session_state).map_err(js_error)?;
    open_dm(
        &material,
        wire,
        viewer_user_uuid,
        expected_sender_user_uuid,
        expected_sender_device_uuid.as_deref(),
        allow_unsigned_legacy,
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

#[cfg(test)]
mod tests {
    use super::*;

    use fscp_client::{
        BuildFscpWireEnvelopeParams, FscpWireClock, build_fscp_wire_envelope,
        create_initial_fscp_identity, derive_agreement_public_key_bytes,
        profile_record_from_local_material,
    };
    use fscp_crypto::CryptoError;
    use fscp_crypto::random::SecureRandom;
    use uuid::Uuid;

    const SENDER: &str = "11111111-1111-4111-8111-111111111111";
    const RECEIVER: &str = "22222222-2222-4222-8222-222222222222";
    const OTHER_SENDER: &str = "33333333-3333-4333-8333-333333333333";
    const MESSAGE: &str = "44444444-4444-4444-8444-444444444444";
    const MESSAGE_KEY: &str = "55555555-5555-4555-8555-555555555555";
    const CREATED_AT: &str = "2026-11-29T12:00:00.000Z";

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

    #[test]
    fn abi_version_is_pinned() {
        assert_eq!(fscp_abi_version(), FSCP_FACADE_ABI_VERSION);
        assert_eq!(fscp_abi_version(), 1);
    }

    #[test]
    fn error_codes_are_frozen_one_through_twelve() {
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
        ];
        for (variant, code) in frozen {
            assert_eq!(variant.code(), code, "{variant:?}");
        }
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
                    parse_session_state(blob),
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

        let state = fscp_import_session_state(&serialize(&receiver)).expect("state");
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
        let state = fscp_import_session_state(&serialize(&material(53))).expect("state");

        assert_eq!(
            open_dm(&state.material, &wire, OTHER_SENDER, SENDER, None, false),
            Err(FscpFacadeErrorCode::NoRecipientEntry)
        );
    }

    #[test]
    fn a_mismatched_sender_fails_closed() {
        let sender = material(61);
        let receiver = material(62);
        let wire = dm_wire(&sender, &receiver, "who sent this");
        let state = fscp_import_session_state(&serialize(&receiver)).expect("state");

        assert_eq!(
            open_dm(&state.material, &wire, RECEIVER, OTHER_SENDER, None, false),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
        assert_eq!(
            open_dm(
                &state.material,
                &wire,
                RECEIVER,
                SENDER,
                Some(OTHER_SENDER),
                false
            ),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
        assert_eq!(
            open_dm(
                &state.material,
                &wire,
                RECEIVER,
                SENDER,
                Some("66666666-6666-4666-8666-666666666666"),
                false
            ),
            Err(FscpFacadeErrorCode::SenderMismatch)
        );
    }

    #[test]
    fn a_tampered_wire_maps_onto_a_stable_code() {
        let sender = material(71);
        let receiver = material(72);
        let wire = dm_wire(&sender, &receiver, "tamper me");
        let state = fscp_import_session_state(&serialize(&receiver)).expect("state");

        assert_eq!(
            open_dm(&state.material, "not-fscp", RECEIVER, SENDER, None, false),
            Err(FscpFacadeErrorCode::NotFscpWire)
        );

        let mut bytes = wire.into_bytes();
        let last = bytes.len() - 2;
        bytes[last] = if bytes[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).expect("utf8");
        let code = open_dm(&state.material, &tampered, RECEIVER, SENDER, None, false)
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
}
