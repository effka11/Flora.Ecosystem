//! FCS-2 v2 surface (feature `fcs2`).
//!
//! Portable, I/O-free building blocks owned by `fscp-core`: v2 canonical JSON,
//! FCS-2 identifiers, the single hybrid signature verifier, active
//! `UserDeviceKey` v2 bundle verification, the DM AAD/preimage builders, the
//! §6.2 plaintext padding and the §6/§7.8/§8 envelope structure and validation.
//! This module is additive; the v1 wire validator above remains frozen and
//! unchanged.

pub mod aad;
pub mod bundle;
pub mod canonical;
pub mod envelope;
pub mod hybrid_signature;
pub mod ids;
pub mod plaintext;

pub use aad::{
    AAD_SEPARATOR_V2, ENVELOPE_SIGNATURE_DOMAIN_V2, FRANK_FIELD_ABSENT_V2,
    MESSAGE_BODY_AAD_DOMAIN_V2, MessageBodyAadInputV2, RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V2,
    RecipientKeyEnvelopeAadInputV2, envelope_signature_preimage_v2, frank_field_v2,
    message_body_aad_v2, recipient_key_envelope_aad_v2,
};
pub use bundle::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
pub use canonical::{canonical_json_v2, canonical_json_v2_bytes};
pub use envelope::{
    DeviceKeyRefV2, EnvelopeErrorV2, EnvelopeRecipientPolicyV2, FSCP_V2_AEAD_NAME,
    FSCP_V2_AEAD_NONCE_BYTES, FSCP_V2_CREATED_AT_BYTES, FSCP_V2_CRYPTO_SUITE,
    FSCP_V2_DH_PUBLIC_BYTES, FSCP_V2_ED25519_PUBLIC_KEY_BYTES, FSCP_V2_ED25519_SIGNATURE_BYTES,
    FSCP_V2_FRANK_TAG_BYTES, FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH, FSCP_V2_MAX_BODY_CIPHER_BYTES,
    FSCP_V2_MAX_COUNTER, FSCP_V2_MAX_INNER_BYTES, FSCP_V2_MAX_RECIPIENT_ENTRY_BYTES,
    FSCP_V2_MAX_RECIPIENTS, FSCP_V2_MAX_WIRE_CHARS, FSCP_V2_MIN_BODY_CIPHER_BYTES,
    FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES, FSCP_V2_SESSION_ID_BYTES, FSCP_V2_WIRE_PREFIX,
    FSCP_V2_WRAPPED_BODY_KEY_BYTES, HandshakeV2, MessageEnvelopeV2, RatchetHeaderV2, RecipientV2,
    SenderSignatureV2, SenderSigningPublicKeyV2, VerifiedEnvelopeSenderV2,
    check_envelope_recipients_v2, encode_fscp2_wire_v2, envelope_body_aad_v2,
    envelope_recipient_refs_v2, parse_created_at_v2, parse_fscp2_wire_v2,
    recipient_key_envelope_aad_for_v2, self_copy_targets_v2, validate_envelope_policy_v2,
    validate_message_envelope_v2, verify_envelope_sender_v2, verify_envelope_signature_v2,
};
pub use hybrid_signature::verify_hybrid_signature_v2;
pub use ids::{
    conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
    session_id_v2,
};
pub use plaintext::{
    FSCP_V2_MAX_TEXT_BYTES, FSCP_V2_PLAINTEXT_KINDS, MessagePlaintextErrorV2,
    PAD_FIELD_OVERHEAD_BYTES_V2, PAD_LARGE_STEP_V2, PAD_SMALL_LIMIT_BYTES_V2, PAD_SMALL_STEP_V2,
    PaddingV2, PlaintextPadErrorV2, pad_plaintext_json_v2, padding_v2,
    validate_message_plaintext_v2, validate_padded_plaintext_json_v2,
};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod envelope_tests;
