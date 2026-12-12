//! Executable binding manifest for the FCS2-6 vector audit (`FCS2-6-E`).
//!
//! Every `required item` identifier from `documents/plan/fcs2_6_vectors_audit.md`
//! §2 and §2.1 maps to the test source file and test function that currently cover
//! it, plus a harness golden where the audit names one. The table is static: a
//! renamed or deleted test, a moved file, or a missing golden fails the tests.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the runtime reads of repository files: shipped code stays I/O-free.

#[cfg(test)]
mod manifest {
    use sha2::{Digest, Sha256};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    const CLIENT_BACKUP_TESTS: &str = "products/fscp/crates/fscp_client/src/v2/backup_tests.rs";
    const CLIENT_DELIVERY_TESTS: &str = "products/fscp/crates/fscp_client/src/v2/delivery_tests.rs";
    const CLIENT_D2D_TESTS: &str = "products/fscp/crates/fscp_client/src/v2/d2d_tests.rs";
    const CLIENT_DM_ENVELOPE_TESTS: &str =
        "products/fscp/crates/fscp_client/src/v2/dm_envelope_tests.rs";
    const CLIENT_EPOCH_BOOTSTRAP_TESTS: &str =
        "products/fscp/crates/fscp_client/src/v2/epoch_bootstrap_tests.rs";
    const CLIENT_ORGANIZER_TESTS: &str =
        "products/fscp/crates/fscp_client/src/v2/organizer_tests.rs";
    const CLIENT_TESTS: &str = "products/fscp/crates/fscp_client/src/v2/tests.rs";
    const CORE_BACKUP_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/backup_tests.rs";
    const CORE_ENVELOPE_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/envelope_tests.rs";
    const CORE_MEDIA_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/media_tests.rs";
    const CORE_ORGANIZER_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/organizer_tests.rs";
    const CORE_PREVIEW_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/preview_tests.rs";
    const CORE_D2D_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/d2d_tests.rs";
    const CORE_TESTS: &str = "products/fscp/crates/fscp_core/src/v2/tests.rs";
    const SERVER_TESTS: &str =
        "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/tests.rs";
    const SERVER_VECTOR_TESTS: &str = "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/vector_tests.rs";
    const SERVER_LIFECYCLE_TESTS: &str = "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/lifecycle_tests.rs";
    const NOTIFICATIONS_PREVIEW_TESTS: &str = "products/flora_social/crates/modules/flora_notifications/src/application/preview_v2_tests.rs";
    const WEB_FSCP_FACADE: &str =
        "products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs";
    const CHAT_ORGANIZER_V2: &str =
        "products/flora_social/crates/modules/flora_chat_organizer/src/application/organizer_v2.rs";
    const FIRST_CONTACT_TESTS: &str =
        "products/flora_client/crates/flora_client_fscp/tests/v2_first_contact.rs";

    const GOLDEN_PREFIX: &str = "tools/fscp_harness/goldens/";
    const TEST_VECTORS_PREFIX: &str = "documents/test-vectors/";
    const GOLDEN_BACKUP: &str = "tools/fscp_harness/goldens/backup_v2.json";
    const GOLDEN_CANONICAL: &str = "tools/fscp_harness/goldens/canonical_v2.json";
    const GOLDEN_ENVELOPE: &str = "tools/fscp_harness/goldens/envelope_v2.json";
    const GOLDEN_PQXDH: &str = "tools/fscp_harness/goldens/pqxdh_v2.json";
    const GOLDEN_RATCHET: &str = "tools/fscp_harness/goldens/ratchet_v2.json";
    const GOLDEN_SAFETY_NUMBER: &str = "tools/fscp_harness/goldens/safety_number_v2.json";
    const GOLDEN_WIRE_VALIDATOR: &str = "documents/test-vectors/fscp_v2_wire_validator_v1.json";

    struct VectorEntry {
        identifier: &'static str,
        test_file: &'static str,
        test_function: &'static str,
        golden: Option<&'static str>,
    }

    const fn entry(
        identifier: &'static str,
        test_file: &'static str,
        test_function: &'static str,
        golden: Option<&'static str>,
    ) -> VectorEntry {
        VectorEntry {
            identifier,
            test_file,
            test_function,
            golden,
        }
    }

    /// Audit §2 and §2.1 rows, one entry per identifier. The grouped audit rows
    /// (`preview/preview server/client verify` and
    /// `organizer/organizer server/client verify`) are expanded to their three
    /// identifiers each, as the audit defines them in §2.1.
    const MANIFEST: &[VectorEntry] = &[
        // §2 coverage table.
        entry(
            "wordlist",
            CLIENT_BACKUP_TESTS,
            "wordlist_is_bip39_english_in_dictionary_order",
            None,
        ),
        entry(
            "epochSetHash",
            CORE_BACKUP_TESTS,
            "epoch_set_commitment_matches_harness",
            None,
        ),
        entry(
            "ratchetState",
            CORE_BACKUP_TESTS,
            "ratchet_state_skipped_cap_and_canonical_form",
            None,
        ),
        entry(
            "backup-coverage",
            CLIENT_BACKUP_TESTS,
            "build_surface_covers_exactly_the_spec_fields",
            None,
        ),
        entry(
            "epoch binding",
            CLIENT_DM_ENVELOPE_TESTS,
            "envelope_ratchet_round_trip_with_distinct_epochs",
            None,
        ),
        entry(
            "safety number both identities",
            WEB_FSCP_FACADE,
            "safety_number_v2_binds_both_identity_pairs",
            None,
        ),
        entry(
            "session epoch state",
            CLIENT_BACKUP_TESTS,
            "golden_ratchet_state_and_session_epochs_roundtrip",
            None,
        ),
        entry(
            "replay duplicate no-compromise",
            CLIENT_DELIVERY_TESTS,
            "stored_exact_replay_bypasses_every_sender_credential_check",
            None,
        ),
        entry(
            "stale exact replay",
            SERVER_TESTS,
            "exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness",
            None,
        ),
        entry(
            "previewKey null",
            NOTIFICATIONS_PREVIEW_TESTS,
            "preview_key_null_rotation_and_unknown_are_generic_push",
            None,
        ),
        entry(
            "first-recovery",
            SERVER_LIFECYCLE_TESTS,
            "unlock_complete_first_recovery_creates_the_identity_row",
            None,
        ),
        entry(
            "device bundle signature",
            CLIENT_TESTS,
            "active_bundle_verification_and_one_time_pre_key_selection",
            None,
        ),
        entry(
            "media plaintext",
            CLIENT_DM_ENVELOPE_TESTS,
            "media_plaintext_round_trips_through_build_and_open",
            None,
        ),
        entry(
            "canonical Unicode",
            CORE_TESTS,
            "harness_canonical_json_matches",
            Some(GOLDEN_CANONICAL),
        ),
        entry(
            "self-copy count",
            CORE_ENVELOPE_TESTS,
            "fscp_v2_self_copy_count_accepts_32_recipients_with_the_sending_device",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "old-epoch negative",
            CLIENT_DM_ENVELOPE_TESTS,
            "build_rejects_an_old_epoch_self_copy",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "session establishment",
            CLIENT_DELIVERY_TESTS,
            "peer_sessions_prefer_the_smallest_ready_session_id",
            None,
        ),
        entry(
            "new-account init",
            SERVER_LIFECYCLE_TESTS,
            "new_account_init_needs_no_step_up",
            None,
        ),
        entry(
            "current recovery record",
            SERVER_LIFECYCLE_TESTS,
            "recovery_backup_rotation_and_not_found",
            None,
        ),
        entry(
            "approve v2",
            CLIENT_D2D_TESTS,
            "approve_builds_and_verifies_both_halves",
            None,
        ),
        entry(
            "D2D v2",
            CLIENT_D2D_TESTS,
            "d2d_builds_and_opens_to_the_same_material",
            None,
        ),
        entry(
            "fscp_v2_wire_validator_v1",
            SERVER_VECTOR_TESTS,
            "fscp_v2_wire_validator_v1_artifact_cases_match_the_server_codes",
            Some(GOLDEN_WIRE_VALIDATOR),
        ),
        entry(
            "fscp_v2_prekey_lease_snapshot",
            CLIENT_DELIVERY_TESTS,
            "lease_bundle_and_opk_inclusion_verify",
            None,
        ),
        entry(
            "fscp_v2_bundle_revision_inflight",
            SERVER_TESTS,
            "older_revision_inside_the_retained_window_is_accepted",
            None,
        ),
        entry(
            "fscp_v2_unlock_complete_backup_binding",
            CLIENT_BACKUP_TESTS,
            "unlock_payload_must_bind_the_outer_key_backup",
            None,
        ),
        entry(
            "fscp_v2_message_replay",
            SERVER_TESTS,
            "accepted_send_persists_and_consumes_the_single_opk",
            None,
        ),
        entry(
            "fscp_v2_message_replay_epoch",
            SERVER_TESTS,
            "exact_replay_works_for_a_revoked_sender_device",
            None,
        ),
        entry(
            "fscp_v2_unlock_complete",
            CORE_BACKUP_TESTS,
            "unlock_complete_payload_hashes_and_signatures_match_harness",
            None,
        ),
        entry(
            "KDF input/AAD metadata",
            CORE_BACKUP_TESTS,
            "backup_aad_and_kdf_metadata_match_harness",
            None,
        ),
        entry(
            "wordlist AAD",
            CORE_BACKUP_TESTS,
            "recovery_aad_and_wordlist_match_harness",
            None,
        ),
        entry(
            "client verify order",
            CLIENT_DELIVERY_TESTS,
            "invalid_sender_signature_is_rejected_before_unwrap_and_consumes_no_opk",
            None,
        ),
        // The grouped preview and organizer rows are expanded in the §2.1 block
        // below, where the audit lists their identifiers.
        entry(
            "cutover bootstrap",
            SERVER_LIFECYCLE_TESTS,
            "bootstrap_from_active_requires_step_up",
            None,
        ),
        entry(
            "recovery watermark",
            SERVER_LIFECYCLE_TESTS,
            "recovery_revision_below_watermark_is_rejected_without_a_write",
            None,
        ),
        entry(
            "enrollment (pending/active)",
            SERVER_LIFECYCLE_TESTS,
            "pending_enrollment_writes_and_caps_at_sixteen",
            None,
        ),
        entry(
            "pre-key lease/lease owner",
            SERVER_TESTS,
            "lease_reserves_exactly_one_published_opk",
            None,
        ),
        entry(
            "backup watermark/revision conflict",
            CLIENT_BACKUP_TESTS,
            "revision_pin_rejects_a_rollback_within_the_epoch",
            None,
        ),
        entry(
            "lost-response exact-wire retry",
            CLIENT_DELIVERY_TESTS,
            "transport_retry_resends_the_persisted_wire_verbatim",
            None,
        ),
        entry(
            "self-DM",
            CORE_ENVELOPE_TESTS,
            "fscp_v2_self_dm_accepts_every_device_including_the_sender",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "fscp_v2_bundle_identity_rebind",
            CLIENT_DELIVERY_TESTS,
            "rebind_flow_rejects_the_envelope_and_resets_the_verified_safety_state",
            None,
        ),
        entry(
            "fscp_v2_lease_bundle_identity",
            CLIENT_DELIVERY_TESTS,
            "lease_bundle_and_opk_inclusion_verify",
            None,
        ),
        entry(
            "fscp_v2_recipients_incomplete",
            SERVER_TESTS,
            "unknown_or_inactive_recipient_device_is_recipients_incomplete",
            None,
        ),
        entry(
            "fscp_v2_limits_basis",
            CLIENT_BACKUP_TESTS,
            "golden_limits_match_the_constants",
            None,
        ),
        entry(
            "fscp_v2_skipped_cap",
            CLIENT_BACKUP_TESTS,
            "skipped_cap_boundary_is_512",
            None,
        ),
        entry(
            "fscp_v2_d2d_envelope_limit",
            CORE_D2D_TESTS,
            "envelope_limits_match_harness",
            None,
        ),
        entry(
            "fscp_v2_backup_budget_prune",
            CLIENT_BACKUP_TESTS,
            "over_budget_prunes_own_skipped_before_anything_else",
            None,
        ),
        entry(
            "fscp_v2_prekey_lease_request",
            CLIENT_DELIVERY_TESTS,
            "lease_request_json_uses_the_exact_field_names",
            None,
        ),
        entry(
            "fscp_v2_d2d_subset_transfer",
            CLIENT_D2D_TESTS,
            "d2d_open_rejects_a_multi_subset_envelope_in_g1_g2",
            None,
        ),
        entry(
            "safety-number user/epoch binding",
            CLIENT_DM_ENVELOPE_TESTS,
            "harness_safety_number_matches",
            None,
        ),
        entry(
            "backup revision rollback/fresh-install watermark",
            CLIENT_BACKUP_TESTS,
            "fresh_install_admits_only_watermark_and_current_epoch",
            None,
        ),
        entry(
            "recipients overflow",
            SERVER_TESTS,
            "more_than_32_recipients_is_recipients_limit_exceeded",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "non-canonical date/padding negatives",
            CLIENT_DM_ENVELOPE_TESTS,
            "open_rejects_plaintext_rules_and_oversized_padding",
            None,
        ),
        // §2.1 additional identifiers named by `FCS2-G1`.
        entry(
            "fscp_v2_pqxdh_transcript",
            CLIENT_TESTS,
            "pqxdh_with_one_time_pre_key_matches_harness",
            Some(GOLDEN_PQXDH),
        ),
        entry(
            "fscp_v2_message_transcript",
            CLIENT_DM_ENVELOPE_TESTS,
            "harness_envelope_builds_byte_exact",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "fscp_v2_ratchet",
            CLIENT_TESTS,
            "pqxdh_session_ratchet_round_trip",
            Some(GOLDEN_RATCHET),
        ),
        entry(
            "fscp_v2_initiator_ready",
            FIRST_CONTACT_TESTS,
            "a_first_contact_wire_answers_its_handshake_and_then_opens",
            None,
        ),
        entry(
            "fscp_v2_backup",
            CLIENT_BACKUP_TESTS,
            "golden_backup_opens_and_reseals_to_the_same_bytes",
            Some(GOLDEN_BACKUP),
        ),
        entry(
            "fscp_v2_recovery",
            CLIENT_BACKUP_TESTS,
            "golden_recovery_opens_and_reseals",
            Some(GOLDEN_BACKUP),
        ),
        entry(
            "fscp_v2_safety_number",
            WEB_FSCP_FACADE,
            "safety_number_v2_matches_the_harness_golden",
            Some(GOLDEN_SAFETY_NUMBER),
        ),
        entry(
            "fscp_v2_device_approve",
            CLIENT_D2D_TESTS,
            "approve_builds_and_verifies_both_halves",
            None,
        ),
        entry(
            "fscp_v2_device_enrollment",
            SERVER_LIFECYCLE_TESTS,
            "pending_enrollment_writes_and_caps_at_sixteen",
            None,
        ),
        entry(
            "fscp_v2_bootstrap",
            SERVER_LIFECYCLE_TESTS,
            "bootstrap_from_active_requires_step_up",
            None,
        ),
        entry(
            "fscp_v2_prekey_lease",
            SERVER_TESTS,
            "lease_reserves_exactly_one_published_opk",
            None,
        ),
        entry(
            "fscp_v2_backup_manifest",
            SERVER_LIFECYCLE_TESTS,
            "key_backup_cas_and_manifest_roundtrip",
            None,
        ),
        entry(
            "fscp_v2_backup_watermark",
            CLIENT_BACKUP_TESTS,
            "fresh_install_admits_only_watermark_and_current_epoch",
            None,
        ),
        entry(
            "fscp_v2_recovery_records",
            SERVER_LIFECYCLE_TESTS,
            "recovery_backup_rotation_and_not_found",
            None,
        ),
        entry(
            "fscp_v2_epoch_binding",
            CLIENT_DM_ENVELOPE_TESTS,
            "envelope_ratchet_round_trip_with_distinct_epochs",
            None,
        ),
        entry(
            "fscp_v2_session_epoch_state",
            CLIENT_BACKUP_TESTS,
            "golden_ratchet_state_and_session_epochs_roundtrip",
            None,
        ),
        entry(
            "fscp_v2_replay_duplicate_no_compromise",
            CLIENT_DELIVERY_TESTS,
            "fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays",
            None,
        ),
        entry(
            "fscp_v2_preview_key_absent",
            NOTIFICATIONS_PREVIEW_TESTS,
            "preview_key_null_rotation_and_unknown_are_generic_push",
            None,
        ),
        entry(
            "fscp_v2_first_recovery",
            SERVER_LIFECYCLE_TESTS,
            "unlock_complete_first_recovery_creates_the_identity_row",
            None,
        ),
        entry(
            "fscp_v2_self_dm",
            CORE_ENVELOPE_TESTS,
            "fscp_v2_self_dm_accepts_every_device_including_the_sender",
            Some(GOLDEN_ENVELOPE),
        ),
        entry(
            "fscp_v2_unlock_complete_v2_domain",
            CORE_BACKUP_TESTS,
            "unlock_complete_payload_hashes_and_signatures_match_harness",
            None,
        ),
        entry(
            "fscp_v2_d2d_recovery",
            CLIENT_D2D_TESTS,
            "d2d_open_rejects_a_version_1_envelope",
            None,
        ),
        entry(
            "fscp_v2_media",
            CORE_MEDIA_TESTS,
            "constants_and_sizes_match_harness",
            None,
        ),
        entry(
            "fscp_v2_organizer",
            CORE_ORGANIZER_TESTS,
            "golden_hybrid_signature_verifies",
            None,
        ),
        entry(
            "fscp_v2_organizer_server",
            CHAT_ORGANIZER_V2,
            "matching_registry_accepts_the_golden_wire",
            None,
        ),
        entry(
            "fscp_v2_organizer_client_verify",
            CLIENT_ORGANIZER_TESTS,
            "owner_and_epoch_mismatches_are_rejected_before_the_signature",
            None,
        ),
        entry(
            "fscp_v2_preview",
            CORE_PREVIEW_TESTS,
            "aad_digest_preimage_and_signature_match_harness",
            None,
        ),
        entry(
            "fscp_v2_preview_server",
            NOTIFICATIONS_PREVIEW_TESTS,
            "golden_envelope_is_accepted_and_stored_verbatim",
            None,
        ),
        entry(
            "fscp_v2_preview_client_verify",
            CORE_PREVIEW_TESTS,
            "preview_negatives_reject",
            None,
        ),
        entry(
            "fscp_v2_recovery_plaintext",
            CLIENT_BACKUP_TESTS,
            "golden_recovery_opens_and_reseals",
            None,
        ),
        entry(
            "fscp_v2_signed_prekey_lifetime",
            CLIENT_DELIVERY_TESTS,
            "signed_pre_key_is_retained_for_the_whole_epoch",
            None,
        ),
        entry(
            "fscp_v2_backup_passphrase",
            CLIENT_BACKUP_TESTS,
            "golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup",
            None,
        ),
        entry(
            "fscp_v2_normal_epoch_rotation",
            SERVER_LIFECYCLE_TESTS,
            "golden_normal_rotation_locks_the_old_epoch_and_starts_the_new_one_at_revision_one",
            None,
        ),
        entry(
            "fscp_v2_bundle_revision",
            SERVER_LIFECYCLE_TESTS,
            "active_bundle_update_requires_stored_plus_one_and_retains_the_previous",
            None,
        ),
        entry(
            "fscp_v2_prekey_lease_expiry",
            SERVER_TESTS,
            "expired_reserved_lease_is_discarded_and_the_next_lease_uses_another_opk",
            None,
        ),
        entry(
            "fscp_v2_backup_merge",
            CLIENT_BACKUP_TESTS,
            "multi_device_merge_copies_foreign_sessions_and_updates_own",
            None,
        ),
        entry(
            "fscp_v2_backup_limits",
            CLIENT_BACKUP_TESTS,
            "golden_limits_match_the_constants",
            None,
        ),
        entry(
            "fscp_v2_put_key_backup_identity",
            SERVER_LIFECYCLE_TESTS,
            "key_backup_identity_conflict_and_epoch_mismatch",
            None,
        ),
        entry(
            "fscp_v2_post_epochs_signature",
            SERVER_LIFECYCLE_TESTS,
            "epoch_bundle_must_bind_to_the_requested_identity_and_revision",
            None,
        ),
        entry(
            "fscp_v2_unlock_payload_encoding",
            CORE_BACKUP_TESTS,
            "unlock_complete_payload_hashes_and_signatures_match_harness",
            None,
        ),
        entry(
            "fscp_v2_optional_field_presence",
            CLIENT_EPOCH_BOOTSTRAP_TESTS,
            "both_optional_fields_are_sent_together_from_the_plan",
            None,
        ),
        entry(
            "fscp_v2_preview_pad",
            CORE_PREVIEW_TESTS,
            "pad_buckets_match_harness",
            None,
        ),
    ];

    /// The complete identifier list transcribed from audit §2 and §2.1, with the
    /// grouped rows expanded to one identifier per name.
    const EXPECTED_IDENTIFIERS: &[&str] = &[
        // §2 coverage table.
        "wordlist",
        "epochSetHash",
        "ratchetState",
        "backup-coverage",
        "epoch binding",
        "safety number both identities",
        "session epoch state",
        "replay duplicate no-compromise",
        "stale exact replay",
        "previewKey null",
        "first-recovery",
        "device bundle signature",
        "media plaintext",
        "canonical Unicode",
        "self-copy count",
        "old-epoch negative",
        "session establishment",
        "new-account init",
        "current recovery record",
        "approve v2",
        "D2D v2",
        "fscp_v2_wire_validator_v1",
        "fscp_v2_prekey_lease_snapshot",
        "fscp_v2_bundle_revision_inflight",
        "fscp_v2_unlock_complete_backup_binding",
        "fscp_v2_message_replay",
        "fscp_v2_message_replay_epoch",
        "fscp_v2_unlock_complete",
        "KDF input/AAD metadata",
        "wordlist AAD",
        "client verify order",
        "cutover bootstrap",
        "recovery watermark",
        "enrollment (pending/active)",
        "pre-key lease/lease owner",
        "backup watermark/revision conflict",
        "lost-response exact-wire retry",
        "self-DM",
        "fscp_v2_bundle_identity_rebind",
        "fscp_v2_lease_bundle_identity",
        "fscp_v2_recipients_incomplete",
        "fscp_v2_limits_basis",
        "fscp_v2_skipped_cap",
        "fscp_v2_d2d_envelope_limit",
        "fscp_v2_backup_budget_prune",
        "fscp_v2_prekey_lease_request",
        "fscp_v2_d2d_subset_transfer",
        "safety-number user/epoch binding",
        "backup revision rollback/fresh-install watermark",
        "recipients overflow",
        "non-canonical date/padding negatives",
        // §2.1 additional identifiers named by `FCS2-G1`.
        "fscp_v2_pqxdh_transcript",
        "fscp_v2_message_transcript",
        "fscp_v2_ratchet",
        "fscp_v2_initiator_ready",
        "fscp_v2_backup",
        "fscp_v2_recovery",
        "fscp_v2_safety_number",
        "fscp_v2_device_approve",
        "fscp_v2_device_enrollment",
        "fscp_v2_bootstrap",
        "fscp_v2_prekey_lease",
        "fscp_v2_backup_manifest",
        "fscp_v2_backup_watermark",
        "fscp_v2_recovery_records",
        "fscp_v2_epoch_binding",
        "fscp_v2_session_epoch_state",
        "fscp_v2_replay_duplicate_no_compromise",
        "fscp_v2_preview_key_absent",
        "fscp_v2_first_recovery",
        "fscp_v2_self_dm",
        "fscp_v2_unlock_complete_v2_domain",
        "fscp_v2_d2d_recovery",
        "fscp_v2_media",
        "fscp_v2_organizer",
        "fscp_v2_organizer_server",
        "fscp_v2_organizer_client_verify",
        "fscp_v2_preview",
        "fscp_v2_preview_server",
        "fscp_v2_preview_client_verify",
        "fscp_v2_recovery_plaintext",
        "fscp_v2_signed_prekey_lifetime",
        "fscp_v2_backup_passphrase",
        "fscp_v2_normal_epoch_rotation",
        "fscp_v2_bundle_revision",
        "fscp_v2_prekey_lease_expiry",
        "fscp_v2_backup_merge",
        "fscp_v2_backup_limits",
        "fscp_v2_put_key_backup_identity",
        "fscp_v2_post_epochs_signature",
        "fscp_v2_unlock_payload_encoding",
        "fscp_v2_optional_field_presence",
        "fscp_v2_preview_pad",
    ];

    /// Integrity pin for the 14 harness goldens: lowercase hex SHA-256 over the
    /// LF-normalized file bytes, sorted by repo-relative path. The pin watches
    /// the existing golden files only; it does not freeze a consolidated vector
    /// and does not reclassify any identifier in `MANIFEST`.
    #[rustfmt::skip]
    const GOLDEN_DIGESTS: &[(&str, &str)] = &[
        ("tools/fscp_harness/goldens/backup_v2.json", "ea3a4bcd93d53da6d3f10e4cfb1e1a421e5e012fa9129ef14eed2ee8a0924163"),
        ("tools/fscp_harness/goldens/canonical_v2.json", "1accb2f7de85193bad39e2c6323483156def38f4dc4d21921f76af52f181cc32"),
        ("tools/fscp_harness/goldens/d2d_v2.json", "a2a7bd88dcbd0be8707b00f39b72762d48741864da403b34299ab42e9dc66d54"),
        ("tools/fscp_harness/goldens/device_bundle_v2.json", "2d3a676df3297280eae70ad2433193c1dcaee9bc03bff851c6a906ffeb1b441f"),
        ("tools/fscp_harness/goldens/envelope_v2.json", "1558ab83f55bb9c66a262c411238a827772bad7e205cc81a339a35dcc30f02c7"),
        ("tools/fscp_harness/goldens/ids_v2.json", "f4e55336af5f4ac427f3fd11a54518458384d918dfe4007c6e29aef86bc18c73"),
        ("tools/fscp_harness/goldens/media_v2.json", "c45c4d561c2b4ad78503ed2d9ae4dd19185bc9bea670042a42e18a82ff88b959"),
        ("tools/fscp_harness/goldens/normal_epoch_rotation_v2.json", "d0f3612ea008406880bfa79e3a0ed7fc360d77d25fd163177ad7c012fafae542"),
        ("tools/fscp_harness/goldens/organizer_v2.json", "7f3431727111ee9fe5e4db09a519cf06fc29e31ba2b07fcac232f703f6302bda"),
        ("tools/fscp_harness/goldens/pqxdh_v2.json", "b82bf021d63c0f42457261285fe22441892f975752b72d8780dd6921b262af12"),
        ("tools/fscp_harness/goldens/preview_v2.json", "769ffe2021a8269b3f472877c306548687d8fb7c93da020bc002529e474344ec"),
        ("tools/fscp_harness/goldens/ratchet_v2.json", "3451224c7dc40963636b4ef2a519a50a3a7fe611843587cbe4ae5a9ab1245672"),
        ("tools/fscp_harness/goldens/safety_number_v2.json", "533385f26e5a8c01204246cec1da8a224e5b94869368a1cf1392e37a34f0d9a4"),
        ("tools/fscp_harness/goldens/wire_validator_v2.json", "580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25"),
    ];

    /// SHA-256 over `path + "\0" + sha256 + "\n"` for every row of
    /// [`GOLDEN_DIGESTS`] in table order, as UTF-8 bytes.
    const CONSOLIDATED_GOLDEN_DIGEST: &str =
        "ae88c7d7d91b49a8e61ec2e564e2278bad5a4b8c9f6cbcafe75716603643f978";

    /// `CARGO_MANIFEST_DIR` is `products/fscp/crates/fscp_client`; four ancestors
    /// up is the repository root.
    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(4)
            .expect("fscp-client manifest directory has four ancestors up to the repo root")
            .to_path_buf()
    }

    #[test]
    fn fcs2_vector_manifest_entries_resolve_to_real_files_functions_and_goldens() {
        let root = repo_root();
        assert!(
            root.join("documents/plan/fcs2_6_vectors_audit.md")
                .is_file(),
            "repository root {} does not contain the FCS2-6 audit",
            root.display()
        );

        for entry in MANIFEST {
            assert!(
                Path::new(entry.test_file).is_relative(),
                "`{}`: test source `{}` is not repo-relative",
                entry.identifier,
                entry.test_file
            );

            let source_path = root.join(entry.test_file);
            assert!(
                source_path.is_file(),
                "`{}`: test source `{}` is missing",
                entry.identifier,
                entry.test_file
            );
            let source = std::fs::read_to_string(&source_path).unwrap_or_else(|error| {
                panic!(
                    "`{}`: cannot read test source {}: {error}",
                    entry.identifier,
                    source_path.display()
                )
            });

            let needle = format!("fn {}(", entry.test_function);
            assert!(
                source.contains(&needle),
                "`{}`: function `{}` is absent from {}",
                entry.identifier,
                entry.test_function,
                entry.test_file
            );

            if let Some(golden) = entry.golden {
                assert!(
                    golden.starts_with(GOLDEN_PREFIX) || golden.starts_with(TEST_VECTORS_PREFIX),
                    "`{}`: golden `{golden}` is not under {GOLDEN_PREFIX} or {TEST_VECTORS_PREFIX}",
                    entry.identifier
                );
                assert!(
                    root.join(golden).is_file(),
                    "`{}`: golden `{golden}` is missing",
                    entry.identifier
                );
            }
        }
    }

    #[test]
    fn fcs2_vector_manifest_covers_exactly_the_audited_identifiers() {
        let mut seen = BTreeSet::new();
        for entry in MANIFEST {
            assert!(
                seen.insert(entry.identifier),
                "duplicate identifier `{}` in the manifest",
                entry.identifier
            );
        }

        let expected: BTreeSet<&str> = EXPECTED_IDENTIFIERS.iter().copied().collect();
        assert_eq!(
            expected.len(),
            EXPECTED_IDENTIFIERS.len(),
            "EXPECTED_IDENTIFIERS contains duplicate identifiers"
        );

        let missing: Vec<&str> = expected.difference(&seen).copied().collect();
        assert!(
            missing.is_empty(),
            "audited identifiers missing from the manifest: {missing:?}"
        );

        let unexpected: Vec<&str> = seen.difference(&expected).copied().collect();
        assert!(
            unexpected.is_empty(),
            "manifest identifiers absent from the audit: {unexpected:?}"
        );

        assert_eq!(
            MANIFEST.len(),
            EXPECTED_IDENTIFIERS.len(),
            "manifest and audit identifier counts diverge"
        );
    }

    /// Integrity pin over the existing harness goldens: this is not a
    /// consolidated vector freeze and it reclassifies no identifier, it only
    /// detects silent edits to the 14 golden files. The comparison is
    /// CRLF-insensitive because the canonical Git blob is LF while Windows
    /// checkouts are CRLF.
    #[test]
    fn fcs2_golden_digests_match_the_integrity_pin() {
        let root = repo_root();
        assert_eq!(
            GOLDEN_DIGESTS.len(),
            14,
            "the integrity pin must cover every harness golden"
        );

        for pair in GOLDEN_DIGESTS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "GOLDEN_DIGESTS is not sorted by path: `{}` precedes `{}`",
                pair[0].0,
                pair[1].0
            );
        }

        for &(path, expected) in GOLDEN_DIGESTS {
            assert!(
                path.starts_with(GOLDEN_PREFIX),
                "`{path}` is not under {GOLDEN_PREFIX}"
            );
            let full_path = root.join(path);
            let raw = std::fs::read_to_string(&full_path).unwrap_or_else(|error| {
                panic!("cannot read golden {}: {error}", full_path.display())
            });
            let normalized = raw.replace("\r\n", "\n");
            let actual = format!("{:x}", Sha256::digest(normalized.as_bytes()));
            assert_eq!(
                actual, expected,
                "golden `{path}` no longer matches its integrity pin"
            );
        }

        let mut aggregate_input = String::new();
        for &(path, digest) in GOLDEN_DIGESTS {
            aggregate_input.push_str(path);
            aggregate_input.push('\0');
            aggregate_input.push_str(digest);
            aggregate_input.push('\n');
        }
        let aggregate = format!("{:x}", Sha256::digest(aggregate_input.as_bytes()));
        assert_eq!(
            aggregate, CONSOLIDATED_GOLDEN_DIGEST,
            "the consolidated golden digest changed"
        );
    }
}
