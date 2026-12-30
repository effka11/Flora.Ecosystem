//! FSCP client domain — I/O-free client surface (owner: functional product FSCP).
//!
//! Boundaries (`architecture.md` §8.1, INV-19/INV-25):
//!
//! - no I/O: this crate neither reads nor writes files, sockets, processes or environment;
//! - no dependency on `flora-client` (nor on any other Flora.Client crate): transport,
//!   storage and lifecycle are owned by the caller;
//! - the FSM never reads an ambient clock or RNG: `now` and `rng` are injected by the
//!   caller as part of `FscpInput` in P2-F2;
//! - bootstrap policy (`bootstrap.ts`) and login handoff (`login_handoff.ts`) are ported as
//!   pure policy only. Resolving/restoring/publishing material, retries, deadlines and
//!   storage stay in `flora-client` (Stage 2A/P3): see the `bootstrap_policy` module docs for
//!   the exact split;
//! - persistence is owned by `flora-client-fscp-state`; wire constants live in
//!   `fscp-contracts`.
//!
//! Spec: `documents/security/fscp.md`. Purity is enforced by
//! `tools/check_fscp_purity.mjs`.

use std::fmt;

use serde::{Deserialize, Serialize};

#[cfg(feature = "fcs2")]
pub mod v2;

mod bootstrap_policy;
mod canonical;
mod conversation_session;
mod device_recovery;
mod envelope;
mod error;
mod franking;
mod franking_disclosure;
mod franking_review;
mod group;
mod key_backup;
mod local_material;
mod login_handoff;
mod notification_preview;
mod organizer;
mod plaintext;
mod recovery_phrase;
mod recovery_wordlist_en_v1;
mod resilience;
mod safety_number;

#[cfg(test)]
mod bootstrap_policy_tests;
#[cfg(test)]
mod d2d_recovery_vector;
#[cfg(test)]
mod device_recovery_tests;
#[cfg(test)]
mod franking_bundle_tests;
#[cfg(test)]
mod franking_disclosure_bundle_vector_tests;
#[cfg(test)]
mod franking_disclosure_tests;
#[cfg(test)]
mod franking_review_tests;
#[cfg(test)]
mod franking_tests;
#[cfg(test)]
mod franking_vector_tests;
#[cfg(test)]
mod franking_wire_tests;
#[cfg(test)]
mod franking_wire_vector_v1_1_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod key_backup_tests;
#[cfg(test)]
mod local_material_tests;
#[cfg(test)]
mod login_handoff_tests;
#[cfg(test)]
mod notification_preview_tests;
#[cfg(test)]
mod organizer_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod recovery_phrase_tests;
#[cfg(test)]
mod revoked_device_vector;

pub use bootstrap_policy::{
    AccountRequiresKeyRestoreParams, AgreementPublicKeyError, E2E_STATE_NOT_INITIALIZED,
    FscpBootstrapResult, FscpBootstrapStatus, FscpPendingOperation, FscpTransportFailureClass,
    account_requires_key_restore, agreement_pubkeys_equal, can_decrypt_fscp, can_send_fscp,
    decode_agreement_public_key_bytes, has_decrypt_material, should_prefer_backup_over_local,
};
pub use canonical::{V1_WIRE_KEYS, compare_code_units};
// The DM conversation id derivation is owned by `fscp_core`; re-exported so web/native
// adapters import it instead of mirroring the three-line formula.
pub use conversation_session::{
    FSCP_DECRYPT_COMPROMISE_THRESHOLD, FSCP_PROTOCOL_VERSION, FscpDecryptFailureImpact,
    FscpDecryptFailureOutcome, FscpDeviceBindingStatus, FscpInboundDecryptOutcome,
    FscpInboundSenderDevicePolicyOutcome, FscpSessionCompromiseReason, FscpSessionError,
    FscpSessionState, FscpV1ConversationSession, can_send_outbound, classify_decrypt_failure,
    create_conversation_session, evaluate_inbound_sender_device, mark_compromised_local,
    note_inbound_decrypt_failure, note_inbound_decrypted, note_outbound_accepted, re_handshake,
};
pub use device_recovery::{
    BuildDeviceRecoveryEnvelopeParams, DEVICE_APPROVE_CANONICAL_DOMAIN, DEVICE_RECOVERY_AAD_DOMAIN,
    DEVICE_RECOVERY_AEAD_NAME, DEVICE_RECOVERY_SIGNATURE_DOMAIN, DEVICE_RECOVERY_VERSION,
    DeviceApproveFields, DeviceRecoveryAadFields, DeviceRecoveryBuildError,
    DeviceRecoveryExpectations, FSCP_MAX_TRANSFERRED_KEY_EPOCHS, FscpDeviceRecoveryEnvelope,
    FscpDeviceRecoveryEpoch, FscpDeviceRecoveryOpenError, FscpDeviceRecoveryOpenErrorCategory,
    FscpDeviceRecoveryPayload, OpenDeviceRecoveryEnvelopeParams, build_device_recovery_envelope,
    device_agreement_public_key_id, device_approve_canonical, device_recovery_aad_line,
    open_device_recovery_envelope,
};
pub use envelope::{
    BODY_AEAD_NAME, BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams,
    ENVELOPE_SIGNATURE_CONTEXT_V1, FscpAead, FscpDecryptedWire, FscpEnvelopeWire,
    FscpRecipientKeyEnvelopeWire, FscpRecipientWire, FscpWireClock, PAD_FIELD_OVERHEAD_BYTES,
    RKE_ALGORITHM, build_fscp_wire_envelope, decrypt_fscp_wire_envelope,
    decrypt_fscp_wire_envelope_detailed, envelope_wire_for_signing, fscp_plaintext_bucket_bytes,
    is_fscp_wire_payload, pad_plaintext_json_v1, peek_fscp_wire_frank_tag_base64_url,
};
pub use error::{
    EnvelopeBuildError, FscpDecryptError, FscpDecryptFailureCategory, PlaintextError,
    fscp_decrypt_failure_category,
};
pub use franking::{
    FSCP_FRANK_RECEIPT_SIGNATURE_BYTES, FSCP_FRANK_TAG_BYTES, FSCP_FRANKING_BUNDLE_MAX_MESSAGES,
    FSCP_FRANKING_BUNDLE_VERSION_V2, FSCP_FRANKING_CONTEXT_V1, FSCP_FRANKING_DISCLOSURE_AAD_V1,
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FSCP_FRANKING_DISCLOSURE_MAX_BYTES,
    FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES, FSCP_FRANKING_DISCLOSURE_NONCE_BYTES,
    FSCP_FRANKING_DISCLOSURE_VERSION_V1, FSCP_FRANKING_KEY_BYTES, FSCP_FRANKING_RECEIPT_CONTEXT_V1,
    FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES, FSCP_FRANKING_WRAP_CONTEXT_V1,
    FSCP_FRANKING_WRAP_CONTEXT_V2, FSCP_FRANKING_WRAP_EPHEMERAL_BYTES,
    FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS, FSCP_FRANKING_WRAP_MAX_BYTES,
    FSCP_FRANKING_WRAP_NONCE_BYTES, FSCP_FRANKING_WRAP_SALT_BYTES, FrankCommitContextV1,
    FrankComplaintTupleV1, FrankComplaintV1, FrankReceiptContextV1, FrankTag, FrankVerificationV1,
    FrankedPlaintextError, FrankingComplaintBundleInputV2, FrankingComplaintBundleV2,
    FrankingComplaintDisclosureInputV1, FrankingComplaintDisclosureV1,
    FrankingComplaintMissingFieldV1, FrankingComplaintVerdictV1, FrankingDisclosureSealV1,
    FrankingError, FrankingKey, FrankingReportReceiptInput, FrankingReportV1, FrankingReportV2,
    FrankingSealedReportV1, FrankingSealedReportV2, FrankingWrapAadParamsV1,
    FrankingWrapAadParamsV2, FrankingWrapTarget, FrankingWrappedKey, ServerFrankReceiptV1,
    assemble_franking_report_v1, assemble_franking_report_v2, decode_franking_complaint_bundle_v2,
    decode_franking_complaint_disclosure_v1, encode_franking_complaint_bundle_v2,
    encode_franking_complaint_disclosure_v1, frank_commit_input_v1, frank_receipt_payload_v1,
    frank_tag_v1, franking_public_key, franking_report_blocked_by_missing_receipt,
    franking_wrap_aad_v1, franking_wrap_aad_v2, fscp_franking_base64url_max_chars,
    open_franking_disclosure_v1, parse_franked_plaintext_v1, seal_franking_complaint_bundle_v2,
    seal_franking_complaint_disclosure_v1, seal_franking_disclosure_v1, server_franking_key_id,
    sign_frank_receipt, unwrap_report_content_key_v1, unwrap_report_content_key_v2,
    verify_frank_receipt, verify_franked_complaint_v1, verify_franked_message_v1,
    wrap_report_content_key_v1, wrap_report_content_key_v2,
};
pub use franking_disclosure::{
    FrankingComplaintBundleReviewV2, FrankingComplaintReviewV1,
    review_franking_complaint_bundle_v2, review_franking_complaint_bundle_v2_from_base64_url,
    review_franking_complaint_disclosure_v1,
    review_franking_complaint_disclosure_v1_from_base64_url, review_franking_complaint_record_v1,
};
pub use franking_review::{
    FSCP_FRANKING_MAX_OWN_ITEM_ROWS, FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS,
    FSCP_FRANKING_MAX_UUID_CHARS, FSCP_FRANKING_MAX_WRAP_ROWS, FrankingReviewError,
    FrankingReviewOwnItem, FrankingReviewParams, FrankingReviewResult, FrankingReviewVerdict,
    FrankingReviewWrapRef, review_franking_disclosure,
};
pub use fscp_core::dm_conversation_uuid;
pub use group::{
    BuildFscpGroupWireEnvelopeParams, DecryptFscpGroupWireEnvelopeParams,
    FscpGroupDecryptedMessage, FscpGroupEnvelopeWire, FscpGroupRecipientInput,
    GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1, GROUP_ENVELOPE_VERSION, GROUP_MESSAGE_BODY_AAD_DOMAIN_V1,
    GROUP_RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1, GroupEnvelopeBuildError, GroupMessageBodyAadParams,
    GroupRecipientKeyEnvelopeAadParams, build_fscp_group_wire_envelope,
    decrypt_fscp_group_wire_envelope, group_envelope_wire_for_signing, group_message_body_aad_line,
    group_recipient_key_envelope_aad_line, is_fscp_group_wire_payload,
};
pub use key_backup::{
    ConversationKeyBackup, CreateKeyBackupParams, CreateRecoveryBackupParams, FscpBackupState,
    KEY_BACKUP_AAD_DOMAIN_V1, KEY_BACKUP_AEAD_NAME, KEY_BACKUP_KDF_ITERATIONS,
    KEY_BACKUP_KDF_MAX_ITERATIONS, KEY_BACKUP_KDF_MAX_MEMORY_KIB, KEY_BACKUP_KDF_MEMORY_KIB,
    KEY_BACKUP_KDF_MIN_ITERATIONS, KEY_BACKUP_KDF_MIN_MEMORY_KIB,
    KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS, KEY_BACKUP_KDF_NAME, KEY_BACKUP_VERSION, KdfOverrides,
    KdfParams, KeyBackupAadFields, KeyBackupBuildError, KeyBackupClassification, KeyBackupPayload,
    KeyBackupPlaintext, KeyEpochBackupEntry, KeyEpochStatus, RECOVERY_BACKUP_AAD_DOMAIN_V1,
    RECOVERY_BACKUP_KDF_ITERATIONS, RECOVERY_BACKUP_WORDLIST_ID, RECOVERY_BACKUP_WORDS_COUNT,
    RecoveryAadFields, RecoveryBackupPayload, RecoveryWordlist, assert_epoch_set_integrity,
    build_key_backup_aad, build_recovery_aad, classify_key_backup, compute_epoch_set_hash,
    create_key_backup, create_recovery_backup, decrypt_key_backup, decrypt_recovery_backup,
    parse_key_backup_payload, parse_key_backup_plaintext,
};
pub use local_material::{
    AGREEMENT_PRIVATE_KEY_BYTES, FscpDeviceKeys, FscpLocalMaterial, FscpLocalMaterialError,
    FscpProfileRecord, SELF_CHECK_PROBE, SIGNING_PRIVATE_KEY_BYTES,
    agreement_public_key_base64_url, agreement_scalar32_from_box_secret,
    create_initial_fscp_identity, derive_agreement_public_key_bytes,
    local_material_from_profile_record, local_material_self_check,
    profile_record_from_local_material,
};
pub use login_handoff::{DEFAULT_TTL_MS as LOGIN_HANDOFF_DEFAULT_TTL_MS, LoginHandoff};
pub use notification_preview::{
    BuildNotificationPreviewBundleParams, BuildNotificationPreviewParams,
    NOTIFICATION_PREVIEW_AAD_DOMAIN, NOTIFICATION_PREVIEW_AEAD_NAME,
    NOTIFICATION_PREVIEW_MAX_CHARS, NOTIFICATION_PREVIEW_MAX_WIRE_BYTES,
    NOTIFICATION_PREVIEW_PADDING_BUCKETS, NOTIFICATION_PREVIEW_SIGNATURE_DOMAIN,
    NOTIFICATION_PREVIEW_TTL_HOURS, NOTIFICATION_PREVIEW_VERSION, NOTIFICATION_PREVIEW_WIRE_PREFIX,
    NotificationPreviewAadFields, NotificationPreviewBuildError, NotificationPreviewBundleEntry,
    NotificationPreviewBundleTarget, NotificationPreviewEnvelope, NotificationPreviewError,
    NotificationPreviewKind, NotificationPreviewPlaintext, NotificationPreviewVectorOverrides,
    OpenNotificationPreviewParams, build_notification_preview_bundle,
    build_notification_preview_envelope, notification_preview_aad_line,
    open_notification_preview_envelope, parse_notification_preview_envelope,
    truncate_notification_preview,
};
pub use organizer::{
    BuildFscpOrganizerWireEnvelopeParams, DecryptFscpOrganizerWireEnvelopeParams,
    FSCP_ORGANIZER_LABEL_MAX, FSCP_ORGANIZER_MAX_ENTITIES, FSCP_ORGANIZER_STATE_TYPE,
    FSCP_ORGANIZER_STATE_VERSION, FSCP_ORGANIZER_WIRE_VERSION, FscpOrganizerAvatarUri,
    FscpOrganizerDecrypted, FscpOrganizerEntity, FscpOrganizerEntityKind,
    FscpOrganizerEnvelopeWire, FscpOrganizerNormalizeFallback, FscpOrganizerStatePlaintext,
    ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V1, ORGANIZER_SIGNATURE_DOMAIN,
    ORGANIZER_STATE_AAD_DOMAIN_V1, OrganizerEnvelopeBuildError, OrganizerKeyEnvelopeAadParams,
    OrganizerStateAadParams, OrganizerStateError, build_fscp_organizer_wire_envelope,
    decrypt_fscp_organizer_wire_envelope, empty_fscp_organizer_state,
    is_fscp_organizer_wire_payload, normalize_fscp_organizer_state,
    organizer_key_envelope_aad_line, organizer_state_aad_line,
};
pub use plaintext::{
    FscpAssetEncryption, FscpMessageBlock, FscpMessagePlaintext, FscpMessageReplyRef,
    extract_text_from_plaintext, format_photo_preview_count, message_blocks_to_preview,
    normalize_fscp_message_plaintext, plaintext_to_preview,
};
pub use recovery_phrase::{
    generate_recovery_phrase, normalize_recovery_phrase, validate_recovery_phrase,
};
pub use recovery_wordlist_en_v1::{
    RECOVERY_WORDLIST_EN_V1, RECOVERY_WORDLIST_ID, RECOVERY_WORDLIST_WORDS, RECOVERY_WORDS_COUNT,
};
pub use resilience::{FscpBackupError, FscpBackupErrorKind};
pub use safety_number::{
    FSCP_SAFETY_NUMBER_CONTEXT_V1, SafetyNumberInputV1, compare_bytes, compute_safety_number_v1,
    safety_number_preimage_v1,
};

/// Scaffold schema marker of the I/O-free FSCP client surface.
///
/// Pins the shape of this scaffold only: the FSM, its transitions and
/// `FscpInput { now, rng }` arrive in P2-F2. This is not an FSCP wire version —
/// wire versions are owned by `fscp-contracts`.
pub const FSCP_CLIENT_SCHEMA_VERSION: u32 = 1;

/// `state_version` written by [`FscpState::current`].
const CURRENT_STATE_VERSION: u16 = 1;

/// Persisted FSCP state — opaque, versioned payload owned by this crate.
///
/// This is the persistence contract between the pure FSCP FSM and its only writer,
/// `flora-client-fscp-state`: the FSM produces the payload, and the store seals it into a
/// `ClientStateEnvelope` of the matching `fscp.*` kind. The bytes are opaque here;
/// ratchet/session semantics and their transitions arrive in P2-F2.
///
/// The JSON form is `{"state_version":<u16>,"payload":[<u8>,…]}`. Unknown fields, the
/// reserved `state_version: 0` and versions newer than [`CURRENT_STATE_VERSION`] are rejected,
/// so neither a version-0 nor a future state can be read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FscpStateWire")]
pub struct FscpState {
    state_version: u16,
    payload: Vec<u8>,
}

impl FscpState {
    /// State of the current version ([`CURRENT_STATE_VERSION`]) wrapping `payload`.
    #[must_use]
    pub fn current(payload: Vec<u8>) -> Self {
        Self {
            state_version: CURRENT_STATE_VERSION,
            payload,
        }
    }

    /// State rebuilt from its persisted parts.
    ///
    /// # Errors
    ///
    /// Returns [`FscpStateError::ZeroStateVersion`] when `state_version` is `0`: version `0`
    /// is reserved and never names a persistable state. Returns
    /// [`FscpStateError::UnsupportedStateVersion`] when `state_version` is newer than
    /// [`CURRENT_STATE_VERSION`]: an unknown future state fails closed instead of being read
    /// with stale semantics.
    pub fn from_parts(state_version: u16, payload: Vec<u8>) -> Result<Self, FscpStateError> {
        match state_version {
            0 => Err(FscpStateError::ZeroStateVersion),
            version if version > CURRENT_STATE_VERSION => {
                Err(FscpStateError::UnsupportedStateVersion {
                    found: version,
                    supported: CURRENT_STATE_VERSION,
                })
            }
            _ => Ok(Self {
                state_version,
                payload,
            }),
        }
    }

    /// Version of the persisted state format.
    #[must_use]
    pub const fn state_version(&self) -> u16 {
        self.state_version
    }

    /// Opaque state payload.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Consumes the state and returns its persisted parts.
    #[must_use]
    pub fn into_parts(self) -> (u16, Vec<u8>) {
        (self.state_version, self.payload)
    }
}

/// Wire form of [`FscpState`]: rejects unknown fields before [`FscpState::from_parts`]
/// applies the version rule.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FscpStateWire {
    state_version: u16,
    payload: Vec<u8>,
}

impl TryFrom<FscpStateWire> for FscpState {
    type Error = FscpStateError;

    fn try_from(wire: FscpStateWire) -> Result<Self, Self::Error> {
        Self::from_parts(wire.state_version, wire.payload)
    }
}

/// Error returned when parts do not form a valid [`FscpState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpStateError {
    /// `state_version` was `0`, which is reserved.
    ZeroStateVersion,
    /// `state_version` is newer than the version this build supports.
    UnsupportedStateVersion {
        /// Version found in the persisted state.
        found: u16,
        /// Newest version this build can read.
        supported: u16,
    },
}

impl fmt::Display for FscpStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroStateVersion => f.write_str("FSCP state version 0 is reserved"),
            Self::UnsupportedStateVersion { found, supported } => write!(
                f,
                "unsupported FSCP state version {found} (current is {supported})"
            ),
        }
    }
}

impl std::error::Error for FscpStateError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_version_is_pinned() {
        assert_eq!(FSCP_CLIENT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn current_uses_version_1_and_keeps_payload() {
        let state = FscpState::current(vec![0x00, 0x01, 0x02, 0x03]);
        assert_eq!(state.state_version(), 1);
        assert_eq!(state.payload(), &[0x00, 0x01, 0x02, 0x03]);
        assert_eq!(state.into_parts(), (1, vec![0x00, 0x01, 0x02, 0x03]));
    }

    #[test]
    fn from_parts_accepts_the_current_version() {
        let state = FscpState::from_parts(1, vec![7]).expect("version 1 is supported");
        assert_eq!(state.into_parts(), (1, vec![7]));
    }

    #[test]
    fn from_parts_rejects_newer_versions() {
        for version in [2, u16::MAX] {
            assert_eq!(
                FscpState::from_parts(version, vec![7]),
                Err(FscpStateError::UnsupportedStateVersion {
                    found: version,
                    supported: 1,
                }),
                "version {version} must fail closed"
            );
        }
    }

    #[test]
    fn from_parts_rejects_version_0() {
        assert_eq!(
            FscpState::from_parts(0, Vec::new()),
            Err(FscpStateError::ZeroStateVersion)
        );
    }

    #[test]
    fn json_shape_is_pinned() {
        let json =
            serde_json::to_string(&FscpState::current(vec![0, 1, 2, 3])).expect("state serializes");
        assert_eq!(json, r#"{"state_version":1,"payload":[0,1,2,3]}"#);
    }

    #[test]
    fn json_round_trips() {
        let state = FscpState::current(vec![0xde, 0xad, 0xbe, 0xef]);
        let json = serde_json::to_string(&state).expect("state serializes");
        assert_eq!(
            serde_json::from_str::<FscpState>(&json).expect("state deserializes"),
            state
        );
    }

    #[test]
    fn json_rejects_version_0() {
        let error = serde_json::from_str::<FscpState>(r#"{"state_version":0,"payload":[]}"#)
            .expect_err("version 0 must be rejected");
        assert!(
            error
                .to_string()
                .contains("FSCP state version 0 is reserved"),
            "{error}"
        );
    }

    #[test]
    fn json_rejects_newer_version() {
        let error = serde_json::from_str::<FscpState>(r#"{"state_version":2,"payload":[0,1]}"#)
            .expect_err("newer versions must be rejected");
        assert!(
            error
                .to_string()
                .contains("unsupported FSCP state version 2"),
            "{error}"
        );
    }

    #[test]
    fn json_rejects_unknown_fields() {
        let error =
            serde_json::from_str::<FscpState>(r#"{"state_version":1,"payload":[],"ratchet":{}}"#)
                .expect_err("unknown fields must be rejected");
        assert!(error.to_string().contains("unknown field"), "{error}");
    }

    #[test]
    fn zero_version_is_a_std_error() {
        let error: &dyn std::error::Error = &FscpStateError::ZeroStateVersion;
        assert_eq!(error.to_string(), "FSCP state version 0 is reserved");
    }

    #[test]
    fn unsupported_version_is_a_std_error() {
        let error: &dyn std::error::Error = &FscpStateError::UnsupportedStateVersion {
            found: 2,
            supported: 1,
        };
        assert_eq!(
            error.to_string(),
            "unsupported FSCP state version 2 (current is 1)"
        );
    }
}
