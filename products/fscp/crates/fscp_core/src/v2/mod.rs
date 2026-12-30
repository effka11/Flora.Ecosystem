//! FCS-2 v2 surface (feature `fcs2`).
//!
//! Portable, I/O-free building blocks owned by `fscp-core`: v2 canonical JSON,
//! FCS-2 identifiers, the single hybrid signature verifier, active
//! `UserDeviceKey` v2 bundle verification, the DM AAD/preimage builders, the
//! §6.2 plaintext padding and the §6/§7.8/§8 envelope structure and validation,
//! plus the §10 backup/recovery/unlock builders, §11 media framing, §13 organizer
//! wire/AAD/preimage, §14 preview pad/AAD/preimage and §10.4 D2D
//! AAD/preimage/epoch-set checks.
//! This module is additive; the v1 wire validator above remains frozen and
//! unchanged.

pub mod aad;
pub mod backup;
pub mod bundle;
pub mod canonical;
pub mod d2d;
pub mod device_proof;
pub mod envelope;
pub mod hybrid_signature;
pub mod ids;
pub mod media;
pub mod organizer;
pub mod plaintext;
pub mod preview;

pub use aad::{
    AAD_SEPARATOR_V2, ENVELOPE_SIGNATURE_DOMAIN_V2, FRANK_FIELD_ABSENT_V2,
    MESSAGE_BODY_AAD_DOMAIN_V2, MessageBodyAadInputV2, RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V2,
    RecipientKeyEnvelopeAadInputV2, envelope_signature_preimage_v2, frank_field_v2,
    message_body_aad_v2, recipient_key_envelope_aad_v2,
};
pub use backup::{
    ARGON2_OUTPUT_BYTES_V2, ARGON2_SALT_BYTES_V2, BACKUP_AAD_DOMAIN_V2, BACKUP_AEAD_NAME_V2,
    BACKUP_KDF_MIN_ITERATIONS_V2, BACKUP_KDF_MIN_MEMORY_KIB_V2, BACKUP_KDF_NAME_V2,
    BackupAadInputV2, BackupErrorV2, BackupKdfParamsV2, EPOCH_SET_COMMITMENT_SCHEMA_V2,
    EpochSetEntryV2, KDF_MIN_PARALLELISM_V2, MAX_BACKUP_BYTES_V2, MAX_BACKUP_EPOCH_BYTES_V2,
    MAX_BACKUP_PLAINTEXT_BYTES_V2, MAX_SESSION_STATE_BYTES_V2, MAX_SESSIONS_PER_EPOCH_V2,
    MAX_SKIPPED_KEYS_V2, RECOVERY_AAD_DOMAIN_V2, RECOVERY_KDF_MIN_ITERATIONS_V2,
    RECOVERY_WORDLIST_ID_V2, RECOVERY_WORDS_COUNT_V2, RecoveryAadInputV2,
    UNLOCK_COMPLETE_DOMAIN_V2, UNLOCK_IDENTITY_KEYS_SCHEMA_V2, UnlockCompleteFieldsV2,
    UnlockIdentityKeyV2, backup_aad_v2, epoch_set_commitment_v2, epoch_set_hash_v2,
    new_device_key_bundle_hash_v2, recovery_aad_v2, unlock_complete_payload_v2,
    unlock_identity_keys_hash_v2, validate_backup_plaintext_v2, validate_wordlist_metadata_v2,
};
pub use bundle::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
pub use canonical::{canonical_json_v2, canonical_json_v2_bytes};
pub use d2d::{
    D2D_AAD_DOMAIN_V2, D2D_AEAD_NAME_V2, D2D_SIGNATURE_DOMAIN_V2, D2dAadInputV2, D2dErrorV2,
    MAX_D2D_ENVELOPE_BYTES_V2, MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2, MAX_D2D_STAGED_PLAINTEXT_BYTES_V2,
    MAX_D2D_TRANSFERRED_EPOCHS_V2, d2d_aad_v2, d2d_canonical_without_signature_v2,
    d2d_signature_preimage_v2, validate_d2d_envelope_limits_v2, validate_d2d_epoch_lists_v2,
    validate_d2d_plaintext_v2,
};
pub use device_proof::{
    DEVICE_REQUEST_PROOF_DOMAIN_V2, DEVICE_REQUEST_PROOF_MAX_PATH_CHARS_V2,
    DEVICE_REQUEST_PROOF_MAX_SKEW_SECONDS_V2, DEVICE_REQUEST_PROOF_NONCE_BYTES_V2,
    DeviceRequestProofErrorV2, DeviceRequestProofFieldsV2, DeviceRequestProofHeaderV2,
    device_request_proof_preimage_v2, parse_device_request_proof_header_v2,
};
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
pub use media::{
    FSCP_V2_MEDIA_ALGORITHM, FSCP_V2_MEDIA_CHUNK_OVERHEAD, FSCP_V2_MEDIA_CHUNK_SIZE,
    FSCP_V2_MEDIA_ENCRYPTION_VERSION, FSCP_V2_MEDIA_HEADER_BYTES, FSCP_V2_MEDIA_KEY_BYTES,
    FSCP_V2_MEDIA_MAX_IMAGE_BYTES, FSCP_V2_MEDIA_MAX_VIDEO_BYTES, FSCP_V2_MEDIA_MAX_VOICE_BYTES,
    MediaErrorV2, MediaKindV2, media_chunk_count_v2, media_chunk_lengths_v2,
    media_max_plaintext_size_v2, media_stream_length_v2, validate_media_encryption_block_v2,
};
pub use organizer::{
    ORGANIZER_BODY_AAD_DOMAIN_V2, ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V2,
    ORGANIZER_SIGNATURE_DOMAIN_V2, ORGANIZER_V2_MAX_BODY_CIPHER_BYTES, ORGANIZER_V2_MAX_RECIPIENTS,
    ORGANIZER_V2_MIN_BODY_CIPHER_BYTES, ORGANIZER_V2_SALT_BYTES, ORGANIZER_V2_STATE_KEY_BYTES,
    ORGANIZER_V2_WIRE_PREFIX, ORGANIZER_V2_WRAPPED_STATE_KEY_BYTES, OrganizerBodyAadInputV2,
    OrganizerEnvelopeV2, OrganizerKeyEnvelopeAadInputV2, OrganizerRecipientV2,
    OrganizerWireErrorV2, encode_fscporg2_wire_v2, is_organizer_v2_wire, organizer_body_aad_v2,
    organizer_canonical_without_signature_v2, organizer_envelope_body_aad_v2,
    organizer_envelope_key_aad_v2, organizer_key_envelope_aad_v2, organizer_signature_preimage_v2,
    parse_fscporg2_wire_v2, validate_organizer_envelope_v2, verify_organizer_signature_v2,
};
pub use plaintext::{
    FSCP_V2_MAX_TEXT_BYTES, FSCP_V2_PLAINTEXT_KINDS, MessagePlaintextErrorV2,
    PAD_FIELD_OVERHEAD_BYTES_V2, PAD_LARGE_STEP_V2, PAD_SMALL_LIMIT_BYTES_V2, PAD_SMALL_STEP_V2,
    PaddingV2, PlaintextPadErrorV2, pad_plaintext_json_v2, padding_v2,
    validate_message_plaintext_v2, validate_padded_plaintext_json_v2,
};
pub use preview::{
    PREVIEW_AAD_DOMAIN_V2, PREVIEW_MAX_CODE_POINTS_V2, PREVIEW_PAD_BUCKETS_V2,
    PREVIEW_PAD_FIELD_OVERHEAD_V2, PREVIEW_SIGNATURE_DOMAIN_V2, PREVIEW_WRAP_KEY_BYTES_V2,
    PreviewAadInputV2, PreviewErrorV2, PreviewPaddingV2, parse_padded_preview_v2, preview_aad_v2,
    preview_canonical_without_signature_v2, preview_padding_v2, preview_signature_preimage_v2,
    preview_wire_sha256_v2, validate_padded_preview_v2,
};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod envelope_tests;

#[cfg(test)]
#[path = "backup_tests.rs"]
mod backup_tests;

#[cfg(test)]
#[path = "media_tests.rs"]
mod media_tests;

#[cfg(test)]
#[path = "preview_tests.rs"]
mod preview_tests;

#[cfg(test)]
#[path = "d2d_tests.rs"]
mod d2d_tests;

#[cfg(test)]
#[path = "organizer_tests.rs"]
mod organizer_tests;

#[cfg(all(test, feature = "fcs2"))]
#[path = "kat_tests.rs"]
mod kat_tests;
