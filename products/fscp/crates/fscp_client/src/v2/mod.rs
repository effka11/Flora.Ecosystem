//! FCS-2 client core (feature `fcs2`).
//!
//! Additive v2 surface next to the frozen v1 modules: it never imports a v1
//! parser, envelope, RKE or session type. Contents:
//!
//! - [`bundle`] — verified active `UserDeviceKey` v2 material for PQXDH; the
//!   signature check is the single `fscp_core::v2::verify_active_device_bundle_v2`;
//! - [`device`] — pending bundle (`deviceSignature` only), approve/activate
//!   transition with account identity transfer, re-enrollment and v1 rejection
//!   (§3.2/§3.4, D30);
//! - [`identity`] — account identity public halves, cached/registry comparison
//!   and the identity-rebind rejection (D54);
//! - [`organizer`] — organizer v2 verification before any state is applied:
//!   both hybrid signature halves against the account-bound owner bundle, the
//!   body/key AAD lines, `recipientDeviceKeyId`, the monotonic `revision` and
//!   the `recipients[]` set, plus the pure revoke/approve re-wrap plan (§13);
//! - [`prekeys`] — single-OPK lease request/response verification (D43/D55/D63)
//!   and lease-failure re-lease/fallback;
//! - [`retention`] — reserved/consumed OPK and signed pre-key private-half
//!   retention (§3.3);
//! - [`peer_sessions`] — the two directed sessions of a peer, D31 preferred
//!   outgoing and idempotent duplicate handshake;
//! - [`outbound`] — persisted exact wire until ack, retry without re-sign,
//!   `recipients_incomplete` rebuild with a new `messageUuid` (§7.16a);
//! - [`pqxdh`] — initiator/responder transcript, `sessionId` and root key, with
//!   the D36 `(initiatorDeviceUuid, initiatorKeyEpochId, responderKeyEpochId)`
//!   context;
//! - [`ratchet`] — Double Ratchet core: `KDF_RK`/`KDF_CK`, header, message keys,
//!   skipped keys, DH rekey and duplicate/stale classification;
//! - [`session`] — directed session state, `compromised_local` and the
//!   `key_mismatch_suspect` threshold;
//! - [`envelope`] — DM envelope build/open over the ratchet: §6.3 AAD, recipient
//!   wraps, body AEAD, §6.4 signing port, size/recipient limits;
//! - [`safety_number`] — safety number v2 (§9, SHA-512, both identity epochs);
//! - [`ratchet_backup`] — the §10.1 ratchet-state JSON shape (backup logic is
//!   `FCS2-3b-2`);
//! - [`replay`] — duplicate/freshness classification, the pre-unwrap replay
//!   probe, the persisted stored-result contract and the inbound credential
//!   gate (§5.3/§6.5/§7.7, D37);
//! - [`backup`] — key backup v2 record build/open over the §10.1 plaintext
//!   (coverage matrix, AAD, KDF input/domain, canonical plaintext);
//! - [`backup_sync`] — the D22 revision pin, the D26/D35 fresh-install
//!   watermark and the CAS decision;
//! - [`backup_merge`] — user-level epoch/session merge with `merge_conflict`
//!   and `epochSetRevision` rules (D44/D45);
//! - [`backup_budget`] — the D62/D66 limits and the ordered prune policy;
//! - [`recovery`] — the 24-word phrase, the one current recovery record
//!   (D33) and the `unlock-complete.v2` payload with both halves (§10.2/§10.3);
//! - [`approve`] — approve v2: the §3.4 payload, the stored record, both-halves
//!   verification against the approving device's registry binding and the
//!   binding of an approve to a pending target (D30);
//! - [`d2d`] — `DeviceToDeviceRecoveryEnvelopeV2` build/open (§10.4): one
//!   envelope with whole epochs (D67), the 4 MiB / 2 MiB / 8 MiB caps
//!   (D61/D65), source-side target verification with an explicit user
//!   fingerprint confirmation, target-side signature verification against the
//!   account-bound source bundle before any unwrap, and material for one atomic
//!   apply;
//! - [`epoch_bootstrap`] — cutover/new-account first v2 primary epoch
//!   (§3.5/§3.6, D18/D21/D32): the single-epoch backup plaintext, the plan
//!   validator and the exact `POST .../epochs` body with the optional `D29`
//!   `accountRecoverySessionId`/`stepUpToken`;
//! - [`epoch_rotation`] — normal v2 epoch rotation after cutover (§3.7, D41):
//!   the new active genesis bundle with both hybrid signatures, the single-epoch
//!   backup plaintext that drops the old history, the exact `POST .../epochs`
//!   body, the local reset plan and the §16 refusal classification.
//!
//! Storage, clocks, signing keys and transport are owned by the caller;
//! randomness enters only through [`fscp_crypto::v2::SecureRandom`].

pub mod approve;
pub mod backup;
pub mod backup_budget;
pub mod backup_merge;
pub mod backup_sync;
pub mod bundle;
pub mod d2d;
pub mod device;
pub mod envelope;
pub mod epoch_bootstrap;
pub mod epoch_rotation;
pub mod history_backup;
pub mod identity;
pub mod organizer;
pub mod outbound;
pub mod peer_sessions;
pub mod pqxdh;
pub mod prekeys;
pub mod ratchet;
pub mod ratchet_backup;
pub mod recovery;
pub mod replay;
pub mod retention;
pub mod safety_number;
pub mod session;

mod error;

#[cfg(test)]
mod backup_tests;
#[cfg(test)]
mod d2d_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod delivery_tests;

#[cfg(test)]
#[path = "epoch_bootstrap_tests.rs"]
mod epoch_bootstrap_tests;

#[cfg(test)]
#[path = "epoch_rotation_tests.rs"]
mod epoch_rotation_tests;

#[cfg(test)]
#[path = "history_backup_tests.rs"]
mod history_backup_tests;

#[cfg(test)]
#[path = "organizer_tests.rs"]
mod organizer_tests;

#[cfg(test)]
#[path = "vector_manifest_tests.rs"]
mod vector_manifest_tests;

pub use approve::{
    DEVICE_APPROVE_DOMAIN_V2, DeviceApproveApproverStatusV2, DeviceApproveApproverV2,
    DeviceApproveHalvesV2, DeviceApproveInputV2, DeviceApprovePayloadV2,
    DeviceApproveRecordContextV2, DeviceApproveRecordV2, DeviceApproveSignerV2,
    DeviceApproveTargetV2, DeviceApproveVerifierV2, build_device_approve_v2,
    check_approve_covers_pending_target_v2,
};
pub use backup::{
    BACKUP_FORMAT_VERSION_V2, BackupAccountIdentityKeysV2, BackupAeadMetadataV2,
    BackupEpochInputV2, BackupEpochStatusV2, BackupKdfMetadataV2, BackupOpenExpectationV2,
    BackupRecordV2, BackupSealInputV2, BackupSealParamsV2, BackupSessionEntryV2, EpochEntryOwnedV2,
    FSCP_V2_MAX_BACKUP_BYTES, OpenedBackupV2, backup_plaintext_epochs_v2,
    backup_plaintext_primary_key_epoch_id_v2, build_backup_plaintext_v2, epoch_set_entries_v2,
    epoch_set_hash_for_plaintext_v2, epoch_set_manifest_v2, normalize_backup_plaintext_v2,
    open_backup_v2, seal_backup_v2,
};
pub use backup_budget::{
    BackupSessionKeyV2, BackupSessionUsageV2, BackupWritePlanV2, backup_budget_violation_v2,
    plan_backup_write_v2,
};
pub use backup_merge::{BackupMergeInputV2, BackupMergeResultV2, merge_backup_plaintext_v2};
pub use backup_sync::{
    BackupCasVerdictV2, BackupRevisionPinV2, BackupWatermarkV2, admit_backup_on_fresh_install_v2,
    admit_recovery_on_fresh_install_v2, decide_backup_put_v2, next_backup_revision_v2,
};
pub use bundle::{
    ActiveDeviceBundleV2, DeviceBundleExpectation, OneTimePreKeyPublicMaterial,
    PqxdhRecipientPublicMaterial,
};
pub use d2d::{
    BuiltD2dRecoveryV2, D2D_RECOVERY_VERSION_V2, D2dBuildInputV2, D2dEpochInputV2,
    D2dEpochMaterialV2, D2dRecoveryPhraseReasonV2, D2dRecoverySignerV2, D2dSealParamsV2,
    D2dSignatureHalvesV2, D2dTargetApprovalV2, D2dTargetExpectationV2, D2dTargetFingerprintV2,
    D2dTargetPrivateKeysV2, D2dTargetV2, D2dUserConfirmationV2, FSCP_V2_MAX_D2D_ENVELOPE_BYTES,
    FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES, FSCP_V2_MAX_D2D_STAGED_PLAINTEXT_BYTES,
    FSCP_V2_MAX_D2D_TRANSFERRED_EPOCHS, OpenedD2dRecoveryV2, build_d2d_recovery_v2,
    open_d2d_recovery_v2, resolve_d2d_target_v2,
};
pub use device::{
    DeviceIdentityError, FSCP_V2_MAX_ONE_TIME_PREKEYS, PendingDeviceBundleFactsV2,
    PendingDeviceBundleV2, ReEnrollmentPlanV2, check_active_device_activation_v2,
    device_approve_preimage_v2, plan_re_enrollment_v2, validate_pending_device_bundle_shape_v2,
};
pub use envelope::{
    BodyKeyV2, BuiltDmEnvelopeV2, DmEnvelopeInputV2, EnvelopeSignerV2, HandshakeInputV2,
    OpenedDmEnvelopeV2, OwnEnvelopeRecipientV2, RecipientEnvelopeInputV2, VerifiedDmEnvelopeV2,
    build_dm_envelope_v2, open_dm_envelope_v2, open_dm_envelope_with_message_key_v2,
    open_verified_dm_envelope_v2, open_verified_dm_envelope_with_message_key_v2,
    recipient_entry_for_device_v2, verify_dm_envelope_v2,
};
pub use epoch_bootstrap::{
    BootstrapBackupInputV2, BootstrapPlanV2, VerifiedBootstrapV2,
    build_bootstrap_backup_plaintext_v2, build_bootstrap_request_v2, validate_bootstrap_plan_v2,
};
// Parsed envelope types named by the host-side replay/storage helpers.
pub use epoch_rotation::{
    EpochRotationResetV2, EpochRotationSignerV2, FSCP_V2_ROTATION_BACKUP_REVISION,
    FSCP_V2_ROTATION_EPOCH_SET_REVISION, RotationBackupInputV2, RotationDevicePublicKeysV2,
    RotationOneTimePreKeyV2, RotationPlanV2, RotationPreviewKeyV2, RotationSignatureHalvesV2,
    VerifiedRotationV2, build_rotation_backup_plaintext_v2, build_rotation_device_bundle_v2,
    build_rotation_request_v2, classify_epoch_rotation_code_v2, rotation_reset_plan_v2,
    validate_rotation_plan_v2,
};
pub use error::{
    BackupBudgetError, BackupMergeError, BackupOpenError, BackupSealError, BackupSyncError,
    D2dRecoveryError, DeviceApproveError, EnvelopeError, EpochRotationErrorV2,
    EpochRotationRejectV2, PqxdhError, RatchetError, RecoveryPhraseError, ReplayError,
    SafetyNumberError, StateBackupError, UnlockCompleteError,
};
pub use fscp_core::v2::{
    EnvelopeRecipientPolicyV2, MessageEnvelopeV2, RecipientV2, canonical_json_v2_bytes,
    decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
};
pub use history_backup::{
    HISTORY_AEAD_NAME_V2, HISTORY_BACKUP_DOMAIN_V2, HISTORY_BACKUP_FORMAT_VERSION_V2,
    HISTORY_BACKUP_MAX_BYTES_V2, HISTORY_DEFAULT_KDF_DOMAIN_V2, HISTORY_KDF_MAX_ITERATIONS_V2,
    HISTORY_KDF_MAX_MEMORY_KIB_V2, HISTORY_KDF_MIN_ITERATIONS_V2, HISTORY_KDF_MIN_MEMORY_KIB_V2,
    HISTORY_KDF_NAME_V2, HISTORY_KDF_PARALLELISM_V2, HISTORY_KEY_BYTES_V2, HISTORY_MAX_ENTRIES_V2,
    HISTORY_NONCE_BYTES_V2, HISTORY_PLAINTEXT_MAX_BYTES_V2, HISTORY_SALT_BYTES_V2,
    HistoryAeadParamsV2, HistoryBackupEntryV2, HistoryBackupErrorCodeV2, HistoryBackupErrorV2,
    HistoryBackupKeyMaterialV2, HistoryBackupPlaintextV2, HistoryBackupRecordV2,
    HistoryKdfParamsV2, OpenedHistoryBackupV2, SealHistoryBackupInputV2,
    build_history_backup_aad_v2, build_history_backup_entry_v2, decode_strict_base64url_exact_v2,
    default_history_backup_kdf_v2, derive_history_backup_key_v2, history_wire_hash_v2,
    merge_history_backup_plaintext_v2, normalize_fscp_message_plaintext_v2,
    open_history_backup_record_v2, parse_history_backup_key_material_v2,
    parse_history_backup_record_v2, seal_history_backup_record_v2,
    validate_history_backup_plaintext_v2, validate_history_kdf_v2,
};
pub use identity::{
    AccountIdentityPublicV2, IdentityBindingVerdictV2, IdentityVerdictActionV2,
    SenderBundleCheckV2, SenderBundleError, SenderBundleVerdictV2, check_sender_device_bundle_v2,
    classify_account_identity_binding_v2, identity_verdict_action_v2,
};
pub use organizer::{
    OrganizerRewrapPlanV2, OrganizerStateKeyWrapV2, OrganizerVerificationContextV2,
    OrganizerVerifyErrorV2, PlannedOrganizerRecipientV2, VerifiedOrganizerEnvelopeV2,
    plan_organizer_state_key_rewrap_v2, verify_organizer_envelope_v2,
};
pub use outbound::{
    OutboundError, PersistedOutboundSendV2, SendAttemptOutcomeV2, SendRetryActionV2, retry_wire_v2,
    send_retry_action_v2,
};
pub use peer_sessions::FscpV2PeerSessions;
pub use pqxdh::{
    PQXDH_TRANSCRIPT_DOMAIN, PqxdhInitiatorDerivation, PqxdhInitiatorInput,
    PqxdhResponderDerivation, PqxdhResponderInput, PqxdhSessionContext, ResponderOneTimePreKey,
    derive_pqxdh_initiator, derive_pqxdh_responder,
};
pub use prekeys::{
    FSCP_V2_RESERVED_PREKEY_TTL_SECONDS, LeaseBundleExpectationV2, LeaseFailureV2, LeaseRecoveryV2,
    PreKeyLeaseError, PreKeyLeaseRequestV2, VerifiedPreKeyLeaseV2, lease_failure_recovery_v2,
    verify_prekey_lease_v2,
};
pub use ratchet::{
    FSCP_V2_MAX_RATCHET_JUMP, FSCP_V2_MAX_SKIPPED_KEYS, RatchetHeader, RatchetMessageClass,
    RatchetState,
};
pub use ratchet_backup::{
    FSCP_V2_MAX_SESSION_STATE_BYTES, restore_session_from_ratchet_state_v2,
    restore_session_from_ratchet_state_with_role_v2,
};
pub use recovery::{
    EpochUnlockSignatureHalvesV2, OpenedRecoveryV2, RECOVERY_WORDLIST_EN, RECOVERY_WORDLIST_ID_V2,
    RECOVERY_WORDLIST_WORDS_V2, RECOVERY_WORDS_COUNT_V2, RecoveryRecordV2, RecoverySealInputV2,
    UNLOCK_COMPLETE_PAYLOAD_DOMAIN_V2, UnlockCompleteAssemblyV2, UnlockCompleteRequestV2,
    UnlockCompleteSignerV2, build_unlock_complete_v2, generate_recovery_phrase_v2,
    open_recovery_v2, seal_recovery_v2, unlock_complete_assembly_v2, validate_recovery_phrase_v2,
    verify_unlock_complete_payload_v2,
};
pub use replay::{
    DuplicateStatusV2, FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS, FreshnessCheckV2, FreshnessV2,
    InboundCredentialChecksV2, InboundRejectV2, InboundReplayKeysV2, InboundReplayRejectionV2,
    InboundReplayVerdictV2, MessageReplayKeyV2, RatchetPositionStatusV2, RatchetPositionV2,
    ReplayEmitV2, SenderDeviceStatusV2, SenderInboundStateV2, StoredInboundResultV2,
    classify_created_at_freshness_v2, classify_inbound_replay_v2, classify_message_replay_v2,
    classify_ratchet_position_in_state_v2, classify_ratchet_position_v2,
    inbound_credential_checks_v2, inbound_gate_from_verdict_v2, inbound_replay_keys_v2,
    replay_emit_v2, stored_inbound_result_from_wire_v2, stored_inbound_result_v2,
};
pub use retention::{
    ConsumedPreKeyRetentionV2, PreKeyRetentionError, ReservedPreKeyPrivateHalfV2,
    SignedPreKeyRetentionV2,
};
pub use safety_number::{
    SAFETY_NUMBER_DOMAIN_V2, SAFETY_NUMBER_HEX_CHARS_V2, SafetyNumberIdentityV2, SafetyNumberV2,
    safety_number_v2,
};
pub use session::{
    FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD, FscpV2SessionRole, FscpV2SessionState,
    FscpV2SessionStatus,
};
