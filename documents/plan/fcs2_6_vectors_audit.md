# FCS2-6 v2 vectors: аудит покрытия (подготовка консолидированного слайса)

Статус: инвентаризация, не `FCS2-6`. Документ не меняет код, тесты и `documents/test-vectors/**`.
Основание: [`implementation_plan.md`](implementation_plan.md) §10A.1 строка `FCS2-6`, §10A.4 `FCS2-G1`; [`fscp_v2.md`](../security/fscp_v2.md) §16, §17.

## 1. Method

Аудит статический: тесты читались по исходникам, наборы не исполнялись. Домен считается `covered` только если найден указываемый тест, в имени которого назван домен, либо тест содержит точное замороженное имя вектора. Golden-кейс, исполняемый тестом с общим именем, даёт `partial`, а не `covered`. `partial` ставится также, когда покрыта только часть домена из §17; `GAP` ставится, когда покрытия нет.

Пункты строки `FCS2-6`, записанные через `/` как независимые домены, развёрнуты в отдельные строки (например, `wordlist`, `epochSetHash`, `approve v2`, `D2D v2`); текст каждого токена сохранён дословно. Составные домены `preview/preview server/client verify` и `organizer/organizer server/client verify` оставлены одной строкой каждый, потому что §17 задаёт их как один домен с тремя поверхностями.

Точные команды инвентаризации:

```sh
grep -rn "fscp_v2_" products/fscp --include=*.rs --include=*.ts -o --exclude-dir=node_modules
grep -rn "messaging\.e2e\." products backend --include=*.rs --include=*.ts --exclude-dir=node_modules
grep -rnE "^\s*(pub )?(async )?fn [a-z_0-9]+\(" <test-file-or-dir>
grep -rni "<domain term>" products/fscp/crates products/flora_client/crates \
  products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2 \
  --include=*_tests.rs --include=*.rs
grep -n '"label"' tools/fscp_harness/goldens/envelope_v2.json
ls documents/test-vectors
node tools/doc_lint.mjs
node tools/check_path_names.mjs
```

Ключевой результат идентификаторной проверки: `grep -rn "fscp_v2_"` по Rust и TS дереву `products/fscp` даёт единственное совпадение `products/fscp/crates/fscp_core/src/v2/organizer.rs:17`, и это doc-комментарий, не тест. Ни один тест не привязан к имени вектора `fscp_v2_*`. Поэтому покрытие ниже устанавливается по именам тестов, утверждениям и именованным кейсам `tools/fscp_harness/goldens/*.json`, а не по идентификаторам векторов. Это же означает, что строка `covered` подтверждает наличие поведения, но не наличие консолидированного вектора с замороженным именем.

Прочитанные наборы: `products/fscp/crates/fscp_core/src/v2/*_tests.rs`, `products/fscp/crates/fscp_crypto/src/v2/*_tests.rs`, `products/fscp/crates/fscp_client/src/v2/*_tests.rs`, `products/fscp/ts/src/*.test.ts`, `products/flora_client/crates/{flora_client_web,flora_client_fscp,flora_client_native,flora_client_bridge_contracts}`, `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/{tests,lifecycle_tests}.rs`, `products/flora_social/crates/modules/flora_messaging_contracts/src/fscp_v2/tests.rs`, `products/flora_social/crates/modules/flora_notifications/src/{application/preview_v2_tests.rs,http/preview_v2.rs}`, `products/flora_social/crates/modules/flora_chat_organizer/{src/application/organizer_v2.rs,tests/organizer_v2_routes_pg.rs}`, `products/flora_social/crates/modules/flora_messaging/src/http/mod.rs`.

Гейты этой ревизии: до создания документа `node tools/doc_lint.mjs` дал `153 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations`; `node tools/check_path_names.mjs` дал `path-names: ok (3523 paths; baseline 0)`. После создания документа: `doc-lint: 154 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations`; `path-names: ok (3524 paths; baseline 0)`.

## 2. Coverage table

| required item | covering test file(s) | covering test function(s) or exact assertion | status (covered / partial / GAP) |
| --- | --- | --- | --- |
| `wordlist` | `products/fscp/crates/fscp_client/src/v2/backup_tests.rs`; `products/fscp/crates/fscp_core/src/v2/backup_tests.rs` | `wordlist_is_bip39_english_in_dictionary_order`; `generated_phrase_is_24_words_with_a_valid_checksum`; `phrase_validation_rejects_empty_wrong_count_and_foreign_words`; `recovery_aad_and_wordlist_match_harness` (wordlist metadata) | covered |
| `epochSetHash` | core `backup_tests.rs`; client `backup_tests.rs`; client `epoch_rotation_tests.rs`; server `lifecycle_tests.rs` | `epoch_set_commitment_matches_harness`; `golden_plaintext_is_canonical_and_commits_the_epoch_set`; `golden_epoch_set_hash_is_the_plaintext_commitment`; `m5_same_epoch_set_revision_must_keep_the_same_hash` | covered |
| `ratchetState` | core `backup_tests.rs`; client `backup_tests.rs`; client `dm_envelope_tests.rs` | `ratchet_state_skipped_cap_and_canonical_form`; `golden_ratchet_state_and_session_epochs_roundtrip`; `ratchet_state_boundaries` | covered |
| `backup-coverage` | client `backup_tests.rs` | `build_surface_covers_exactly_the_spec_fields`: exact epoch/session key sets; canonical JSON must not contain `organizer`, `senderKey`, `senderKeyId`, `bodyKey`, `preKey`, `signedPreKey`, `oneTimePreKey` (D11/D13/§3.1/D58) | covered |
| `epoch binding` | client `dm_envelope_tests.rs`; client `v2/tests.rs`; server `fscp_v2/tests.rs` | `envelope_ratchet_round_trip_with_distinct_epochs`; `d36_context_and_header_carry_the_expected_fields`; `recipient_device_key_id_must_bind_to_the_active_epoch_device` | covered |
| `safety number both identities` | web `fscp_facade.rs`; native `fscp_v2_sessions.rs`; client `dm_envelope_tests.rs` | `safety_number_v2_binds_both_identity_pairs`; `safety_number_v2_matches_the_harness_golden`; `safety_number_is_128_lowercase_hex_and_order_insensitive`; `harness_safety_number_matches` | covered |
| `session epoch state` | client `backup_tests.rs`; client `v2/tests.rs`; client `d2d_tests.rs` | `golden_ratchet_state_and_session_epochs_roundtrip`; `d36_context_and_header_carry_the_expected_fields`; `d2d_builds_and_opens_to_the_same_material` | covered |
| `replay duplicate no-compromise` | client `delivery_tests.rs`; client `v2/tests.rs` | `stored_exact_replay_bypasses_every_sender_credential_check` asserts `!increment_key_mismatch_suspect`, `!mark_compromised_local`; `superseded_ratchet_key_replay_is_duplicate_without_state_change` | partial: один replay на статус; литерального цикла `3` exact replay нет |
| `stale exact replay` | server `fscp_v2/tests.rs`; client `dm_envelope_tests.rs` | `exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness` (stale `createdAt` +48 h); `replay_and_freshness_classification` | covered |
| `previewKey null` | web `fscp_facade.rs`; notifications `preview_v2_tests.rs`; client `delivery_tests.rs` | `a_web_device_bundle_publishes_a_null_preview_key`; `preview_key_null_rotation_and_unknown_are_generic_push`; `pending_shape_validates_the_preview_key_object` | covered |
| `first-recovery` | server `lifecycle_tests.rs` | `unlock_complete_first_recovery_creates_the_identity_row`; `unlock_complete_repeat_is_idempotent_and_conflicting_identity_is_rejected` | covered |
| `device bundle signature` | client `v2/tests.rs`; client `delivery_tests.rs`; server `fscp_v2/tests.rs` | `active_bundle_verification_and_one_time_pre_key_selection` (tampered signature rejected); `pending_signature_is_bound_to_the_pending_preimage`; `envelope_bundle_with_an_invalid_signature_is_malformed` | covered |
| `media plaintext` | client `dm_envelope_tests.rs`; core `media_tests.rs`; `products/fscp/ts/src/media_v2.test.ts` | `media_plaintext_round_trips_through_build_and_open`; `encryption_block_matches_and_negatives_reject`; `opens the harness-produced single-chunk stream` | covered |
| `canonical Unicode` | core `v2/tests.rs`; core `envelope_tests.rs`; client `dm_envelope_tests.rs` | `harness_canonical_json_matches` over `canonical_v2.json` (cases with `😀` value and `😀`/`￿` keys); `envelope_rejects_version_suite_unknown_and_non_canonical_text` | covered |
| `self-copy count` | core `envelope_tests.rs` + `tools/fscp_harness/goldens/envelope_v2.json` | `harness_recipient_policy_cases` iterates labels `32 recipients with the sending device` (`ok`), `31 recipients without the sending device` (`ok`), `missing self-copy device` (`recipients_incomplete`) | partial: golden-кейсы исполняются, но тест не назван по домену и `fscp_v2_*` идентификатора нет |
| `old-epoch negative` | client `dm_envelope_tests.rs`; server `fscp_v2/tests.rs`; harness golden | `build_rejects_an_old_epoch_self_copy`; `active_sender_device_outside_the_envelope_epoch_is_recipients_incomplete`; golden cases `old-epoch sender device included` and `old-epoch sender device still active` → `recipients_incomplete` | covered |
| `session establishment` | client `delivery_tests.rs`; client `v2/tests.rs`; `v2_session_establish.rs`; `v2_first_contact.rs`; `v2_session_handshake_send.rs` | `peer_sessions_prefer_the_smallest_ready_session_id` (two directed sessions, duplicate insert rejected, min `sessionId`); `consumed_opk_allows_only_same_session_re_reference`; `a_repeated_outbound_establishment_is_refused_and_leaves_the_record_untouched`; `a_redelivered_first_message_is_refused_and_leaves_the_responder_record_untouched`; `a_first_contact_wire_answers_its_handshake_and_then_opens`; `a_transport_failure_retries_the_stored_first_wire_byte_for_byte`; `tampered_ciphertext_is_rejected_by_session_binding` | covered (simultaneous на уровне registry; crossed-handshake E2E отсутствует) |
| `new-account init` | server `lifecycle_tests.rs`; client `epoch_bootstrap_tests.rs` | `new_account_init_needs_no_step_up`; `epoch_exact_replay_is_idempotent_and_different_body_conflicts`; `a_not_initialized_bootstrap_sends_only_the_first_epoch_fields` | covered |
| `current recovery record` | server `lifecycle_tests.rs` | `recovery_backup_rotation_and_not_found`: single record read, unknown id → `RecoveryBackupNotFound`, `revision != stored + 1` → `RecoveryBackupRevisionConflict`, `version: 1` → `RecoveryBackupUnsupportedVersion` | partial: нет ротации на новый `recoveryKeyId`, legacy v1 hidden и отсутствия нескольких v2 records |
| `approve v2` | server `lifecycle_tests.rs`; client `d2d_tests.rs` | `approve_v2_then_active_bundle_publishes`; `approve_v2_with_a_foreign_signature_is_rejected`; `g1_approval_record_roundtrips_to_the_client_shape`; `approve_builds_and_verifies_both_halves`; `approve_rejects_a_single_valid_half`; `approve_rejects_an_inactive_foreign_or_self_approver`; `approve_must_cover_the_pending_signing_keys_not_just_ids` | covered |
| `D2D v2` | client `d2d_tests.rs`; server `lifecycle_tests.rs` | `d2d_builds_and_opens_to_the_same_material`; `d2d_requires_the_users_explicit_confirmation`; `d2d_pending_target_requires_an_approve_record`; `d2d_source_rejects_a_foreign_approver_state`; `d2d_open_rejects_a_signature_from_another_source`; `d2d_open_rejects_wrong_user_target_and_request_ids`; `d2d_open_rejects_a_version_1_envelope`; server `d2d_single_envelope_is_stored_and_fetched`, `d2d_tampered_signature_is_envelope_invalid` | partial: нет negative на истёкший TTL из §17 `fscp_v2_d2d_recovery` |
| `fscp_v2_wire_validator_v1` | server `fscp_v2/tests.rs`; contracts `fscp_v2/tests.rs` | `exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; `missing_pending_or_revoked_sender_record_is_malformed`; `created_at_freshness_is_five_minutes`; `oversized_wire_is_envelope_too_large`; `more_than_32_recipients_is_recipients_limit_exceeded`; `missing_self_copy_is_recipients_incomplete`; `unknown_or_inactive_recipient_device_is_recipients_incomplete`; `duplicate_recipient_is_malformed`; exact code strings asserted in contracts tests | partial: векторного артефакта и теста, привязанного к имени `fscp_v2_wire_validator_v1`, нет; v2-копии `fscp-wire-validator-v1.json` нет |
| `fscp_v2_prekey_lease_snapshot` | client `delivery_tests.rs` | `lease_bundle_and_opk_inclusion_verify`; `lease_expiry_owner_and_inclusion_negatives` (expired, owner mismatch, OPK absent from signed bundle, `deviceKeyId`/user/device mismatch, malformed date) | partial: нет negative на empty-pool snapshot signature; нет identifier-bound вектора |
| `fscp_v2_bundle_revision_inflight` | server `fscp_v2/tests.rs`; client `delivery_tests.rs` | `older_revision_inside_the_retained_window_is_accepted`; `older_revision_outside_the_retained_window_is_malformed`; `older_revision_with_different_security_fields_is_malformed`; `active_bundle_update_requires_stored_plus_one_and_retains_the_previous`; `exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; client `stored_exact_replay_bypasses_every_sender_credential_check` (`bundle_revision_retained: false`) | covered |
| `fscp_v2_unlock_complete_backup_binding` | client `backup_tests.rs` | `unlock_payload_must_bind_the_outer_key_backup` (swapped `backupRevision`, swapped `primaryKeyEpochId`); `golden_negatives_fail_before_or_at_decrypt` (swapped `epochSetHashBase64Url`) | partial: нет явных swap для `backupKeyId` и `epochSetRevision` |
| `fscp_v2_message_replay` | server `fscp_v2/tests.rs` | `accepted_send_persists_and_consumes_the_single_opk`; `exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; `same_message_uuid_with_a_different_wire_is_a_conflict`; `consumed_pre_key_is_accepted_only_for_the_same_sender_and_session`; `created_at_freshness_is_five_minutes` | covered |
| `fscp_v2_message_replay_epoch` | server `fscp_v2/tests.rs`; client `delivery_tests.rs` | `exact_replay_works_for_a_revoked_sender_device`; `exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness` (records, leases, primaries cleared); `missing_pending_or_revoked_sender_record_is_malformed`; client `stored_exact_replay_bypasses_every_sender_credential_check` loops revoked/pending/unknown with `epoch_current: false`, `bundle_revision_retained: false` | covered (server-side `pending` replay не выделен отдельным тестом) |
| `fscp_v2_unlock_complete` | core `backup_tests.rs`; client `backup_tests.rs` | `unlock_complete_payload_hashes_and_signatures_match_harness`; `golden_unlock_payload_hashes_and_both_signature_halves`; `unlock_request_carries_both_halves_per_epoch_and_the_outer_backup`; `unlock_recovered_set_and_signature_shapes_are_enforced` | covered |
| `KDF input/AAD metadata` | core `backup_tests.rs`; client `backup_tests.rs` | `backup_aad_and_kdf_metadata_match_harness`; `golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup`; `golden_aad_lines_carry_kdf_and_aead_metadata`; `golden_negatives_fail_before_or_at_decrypt` (KDF/aead downgrade) | covered |
| `wordlist AAD` | core `backup_tests.rs`; client `backup_tests.rs` | `recovery_aad_and_wordlist_match_harness`; `golden_negatives_fail_before_or_at_decrypt` (unknown `wordlist.id`, wrong `wordsCount` → `ManifestMismatch`) | covered |
| `client verify order` | нет | grep по маркерам `client_verify_order`, `before_unwrap`, `no_anchor` в `products/fscp/crates` и `products/flora_client/crates` даёт только `drop_before_unwrap` (replay emit); `verify_dm_envelope_rejects_tampered_signature` утверждает отказ, но не порядок verify до unwrap и не отсутствие расхода OPK | GAP |
| `preview/preview server/client verify` | core `preview_tests.rs`; notifications `preview_v2_tests.rs`; notifications `http/preview_v2.rs` | `aad_digest_preimage_and_signature_match_harness`; `preview_negatives_reject`; `golden_envelope_is_accepted_and_stored_verbatim`; `tampered_signature_and_aad_fields_are_rejected`; `expired_oversized_and_malformed_wires_are_generic_push`; route tests `malformed_preview_is_generic_push_not_an_http_error`, `preview_routes_require_a_wire_message_uuid` | covered (client verify = shared `fscp_core`; web preview отсутствует по D28; native surface test отсутствует) |
| `organizer/organizer server/client verify` | core `organizer_tests.rs`; client `v2/organizer_tests.rs`; server `organizer_v2.rs`; `organizer_v2_routes_pg.rs` | `golden_hybrid_signature_verifies`; `golden_wire_is_accepted_for_every_owner_device`; `owner_and_epoch_mismatches_are_rejected_before_the_signature`; `tampered_owner_bundle_is_rejected`; server `matching_registry_accepts_the_golden_wire`, `tampered_signature_is_rejected`, `registry_account_identity_must_match_the_epoch`; route `cas_accepts_stored_plus_one_and_conflicts_otherwise` | covered (route test только при `FLORA_FCS2_PG=1`) |
| `cutover bootstrap` | server `lifecycle_tests.rs`; client `epoch_bootstrap_tests.rs`; web `fscp_v2_bootstrap.rs` | `bootstrap_from_active_requires_step_up`; `new_account_init_needs_no_step_up`; `a_locked_bootstrap_sends_the_recovery_session_but_no_step_up`; `an_active_step_up_sends_the_token_verbatim`; `a_not_initialized_bootstrap_sends_only_the_first_epoch_fields`; `an_active_account_without_a_step_up_token_is_refused_before_any_change` | covered |
| `recovery watermark` | нет; код `flora_messaging/src/application/fscp_v2/backup.rs:311`; contracts `fscp_v2/tests.rs` проверяет только строку кода | `grep -rn "RecoveryBackupRevisionBelowWatermark" .../fscp_v2/lifecycle_tests.rs` не даёт совпадений; contracts-тест утверждает маппинг строки `messaging.e2e.recovery_backup.revision_below_watermark`, но не поведение; `recovery_backup_rotation_and_not_found` покрывает только conflict/not-found/version; ветка `primary_key_epoch_id != current primary` не исполняется | GAP |
| `enrollment (pending/active)` | server `lifecycle_tests.rs`; client `delivery_tests.rs` | `pending_enrollment_writes_and_caps_at_sixteen`; `pending_cap_rejects_the_seventeenth_device`; `stale_pending_devices_are_reaped_and_free_a_slot`; `approve_v2_then_active_bundle_publishes`; `active_bundle_requires_pending_and_approve`; `active_bundle_update_requires_stored_plus_one_and_retains_the_previous`; client `active_bundle_activates_only_its_own_pending_device`; `re_enrollment_requires_a_new_device_uuid` | covered |
| `pre-key lease/lease owner` | server `fscp_v2/tests.rs`; client `delivery_tests.rs` | `lease_reserves_exactly_one_published_opk`; `repeated_idempotency_key_returns_the_same_opk_without_burning_another`; `foreign_lease_owner_is_malformed`; `expired_reserved_lease_is_discarded_and_the_next_lease_uses_another_opk`; client `lease_bundle_and_opk_inclusion_verify`; `lease_expiry_owner_and_inclusion_negatives` | covered |
| `backup watermark/revision conflict` | client `backup_tests.rs`; server `lifecycle_tests.rs` | `revision_pin_rejects_a_rollback_within_the_epoch`; `fresh_install_admits_only_watermark_and_current_epoch`; `cas_accepts_only_stored_plus_one`; `key_backup_manifest_hash_mismatch_and_below_watermark`; `key_backup_cas_and_manifest_roundtrip` | covered |
| `lost-response exact-wire retry` | client `delivery_tests.rs`; web `fscp_v2_facade.rs`; `flora_client_fscp/tests/v2.rs`; `v2_session_handshake_send.rs` | `transport_retry_resends_the_persisted_wire_verbatim`; `transport_failure_resends_the_byte_identical_persisted_wire`; `outbound_retry_resends_the_exact_wire_until_ack`; `a_transport_failure_retries_the_stored_first_wire_byte_for_byte` | covered |
| `self-DM` | core `envelope_tests.rs` + harness golden | `harness_recipient_policy_cases` over `envelope_v2.json` cases `self-DM without the sending device` (`recipients_incomplete`) and `self-DM with every device` (`ok`) | partial: golden-кейсы исполняются, но тест не назван по домену и `fscp_v2_*` идентификатора нет |
| `fscp_v2_bundle_identity_rebind` | client `delivery_tests.rs`; server `fscp_v2/tests.rs`; web `fscp_facade.rs` | `sender_bundle_identity_rebind_is_rejected` (`IdentityRebind`, first-contact `key_change_warning`); server `account_identity_rebind_is_malformed`; web `safety_number_v2_verification_resets_on_a_changed_number` | partial: нет одного теста, связывающего rebind с verified/safety reset; registry mismatch покрыт отдельно |
| `fscp_v2_lease_bundle_identity` | client `delivery_tests.rs` | `lease_bundle_and_opk_inclusion_verify` (`IdentityRebind`); `lease_expiry_owner_and_inclusion_negatives` (`DeviceKeyIdMismatch`, `UserMismatch`, `DeviceMismatch`) | partial: нет утверждения, что caller прерывается до Encaps и не расходует OPK |
| `fscp_v2_recipients_incomplete` | server `fscp_v2/tests.rs`; client `delivery_tests.rs`; web `fscp_v2_facade.rs`; harness golden | `unknown_or_inactive_recipient_device_is_recipients_incomplete`; `missing_self_copy_is_recipients_incomplete`; `active_sender_device_outside_the_envelope_epoch_is_recipients_incomplete`; `receiver_without_a_primary_epoch_is_recipients_incomplete`; client `recipients_incomplete_rebuilds_under_a_new_message_uuid`; web `recipients_incomplete_requires_a_fresh_message_uuid_to_rebuild` | covered |
| `fscp_v2_limits_basis` | client `backup_tests.rs`; core `backup_tests.rs` | `golden_limits_match_the_constants`; `encoded_session_cap_is_96_kib`; `sessions_per_epoch_cap_is_256`; `epoch_and_plaintext_caps_are_4_and_8_mib`; `outer_record_cap_is_12_mib`; core `backup_plaintext_is_strict_canonical_and_within_limits` | covered |
| `fscp_v2_skipped_cap` | client `backup_tests.rs`; client `v2/tests.rs`; core `backup_tests.rs` | `skipped_cap_boundary_is_512`; `ratchet_limits_leave_state_untouched` (512-jump accepted, 513th rejected); `ratchet_state_skipped_cap_and_canonical_form` | covered |
| `fscp_v2_d2d_envelope_limit` | core `d2d_tests.rs`; client `d2d_tests.rs`; server `lifecycle_tests.rs` | `envelope_limits_match_harness`; `d2d_single_epoch_over_2_mib_is_recovery_phrase_only`; `d2d_total_staged_over_8_mib_is_recovery_phrase_only`; `d2d_full_set_over_one_envelope_is_recovery_phrase_only`; `d2d_open_rejects_an_oversize_envelope_with_413`; server `d2d_envelope_above_the_four_mib_cap_is_too_large` | covered |
| `fscp_v2_backup_budget_prune` | client `backup_tests.rs` | `over_budget_prunes_own_skipped_before_anything_else`; `auto_prune_only_fully_unused_own_sessions_oldest_first`; `used_own_sessions_need_explicit_confirmation_and_foreign_are_never_listed`; `a_confirmed_key_never_deletes_a_foreign_session`; `a_session_with_sent_messages_is_used_even_with_zero_counters`; `nothing_left_to_prune_is_a_typed_too_large_with_no_rewrite` | covered |
| `fscp_v2_prekey_lease_request` | client `delivery_tests.rs`; server `fscp_v2/tests.rs` | `lease_request_json_uses_the_exact_field_names`; `lease_request_invalid_for_unknown_mismatched_or_inactive_devices`; `nil_fields_in_the_lease_request_are_rejected_without_reservation`; `lease_only_reserves_keys_from_the_current_published_pool` | covered |
| `fscp_v2_d2d_subset_transfer` | client `d2d_tests.rs`; server `lifecycle_tests.rs` | `d2d_open_rejects_a_multi_subset_envelope_in_g1_g2`; server `d2d_subset_count_above_one_is_envelope_invalid` | partial: есть только G1/G2-отказ от multi-subset; сам subset transfer/completion/partial-failure/TTL post-G2 (D64/D67) и вне G1 |
| `safety-number user/epoch binding` | web `fscp_facade.rs`; client `dm_envelope_tests.rs`; `flora_client_bridge_contracts/src/lib.rs` | `safety_number_v2_binds_both_identity_pairs`; `safety_number_v2_is_independent_of_participant_order_and_epochs`; `safety_number_v2_rejects_malformed_identities`; `harness_safety_number_matches`; `the_safety_number_surface_binds_both_identity_pairs` | covered |
| `backup revision rollback/fresh-install watermark` | client `backup_tests.rs`; server `lifecycle_tests.rs` | `revision_pin_rejects_a_rollback_within_the_epoch`; `fresh_install_admits_only_watermark_and_current_epoch`; `cas_accepts_only_stored_plus_one`; `key_backup_manifest_hash_mismatch_and_below_watermark` | covered |
| `recipients overflow` | server `fscp_v2/tests.rs`; core `envelope_tests.rs` + harness golden | `more_than_32_recipients_is_recipients_limit_exceeded`; `more_than_16_active_sender_devices_is_recipients_limit_exceeded`; golden case `recipient budget exceeds 32` → `recipients_limit_exceeded`; `harness_recipient_policy_cases` | covered |
| `non-canonical date/padding negatives` | core `envelope_tests.rs`; client `dm_envelope_tests.rs`; core `organizer_tests.rs`; client `delivery_tests.rs` | `harness_padding_round_trip_and_negatives`; `padding_boundaries_pin_the_step`; `envelope_rejects_version_suite_unknown_and_non_canonical_text`; `open_rejects_plaintext_rules_and_oversized_padding`; `aad_builders_reject_non_canonical_inputs`; `replay_and_freshness_classification` (non-canonical date); `lease_expiry_owner_and_inclusion_negatives` (bad `expiresAt`) | covered |

### 2.1. Дополнительные идентификаторы из §10A.4 `FCS2-G1`

Эти имена не входят в перечень `FCS2-6` дословно, но `FCS2-G1` называет их как обязательные. Строки сгруппированы по общей тестовой поверхности.

| required item | covering test file(s) | covering test function(s) or exact assertion | status (covered / partial / GAP) |
| --- | --- | --- | --- |
| `fscp_v2_pqxdh_transcript` | client `v2/tests.rs` | `pqxdh_with_one_time_pre_key_matches_harness`; `pqxdh_without_one_time_pre_key_matches_harness`; golden `tools/fscp_harness/goldens/pqxdh_v2.json` | covered |
| `fscp_v2_message_transcript` | client `dm_envelope_tests.rs` | `harness_envelope_builds_byte_exact`; `envelope_open_rejects_aad_and_padding_tampering`; golden `envelope_v2.json` | covered |
| `fscp_v2_ratchet` | client `v2/tests.rs` | `pqxdh_session_ratchet_round_trip`; `out_of_order_and_duplicate_do_not_corrupt_state`; `superseded_ratchet_key_replay_is_duplicate_without_state_change`; golden `ratchet_v2.json` | covered |
| `fscp_v2_initiator_ready` | `flora_client_fscp/tests/v2_first_contact.rs`; native/web `the_first_inbound_dm_answers_the_handshake_without_a_prior_session` | `a_first_contact_wire_answers_its_handshake_and_then_opens`; `the_first_inbound_dm_answers_the_handshake_without_a_prior_session` | covered (имя теста не содержит `initiator_ready`) |
| `fscp_v2_backup`, `fscp_v2_recovery` | core/client `v2/backup_tests.rs` | `golden_backup_opens_and_reseals_to_the_same_bytes`; `golden_recovery_opens_and_reseals`; `backup_aad_and_kdf_metadata_match_harness`; golden `backup_v2.json` | covered |
| `fscp_v2_safety_number` | web `fscp_facade.rs`; client `dm_envelope_tests.rs` | `safety_number_v2_matches_the_harness_golden`; `harness_safety_number_matches`; golden `safety_number_v2.json` | covered |
| `fscp_v2_device_approve` | server `lifecycle_tests.rs`; client `d2d_tests.rs` | `approve_v2_then_active_bundle_publishes`; `approve_builds_and_verifies_both_halves`; `approve_rejects_a_single_valid_half` | covered |
| `fscp_v2_device_enrollment` | server `lifecycle_tests.rs`; client `delivery_tests.rs` | `pending_enrollment_writes_and_caps_at_sixteen`; `stale_pending_devices_are_reaped_and_free_a_slot`; `active_bundle_requires_pending_and_approve` | covered |
| `fscp_v2_bootstrap` | server `lifecycle_tests.rs`; client `epoch_bootstrap_tests.rs` | `bootstrap_from_active_requires_step_up`; `a_locked_bootstrap_sends_the_recovery_session_but_no_step_up` | covered |
| `fscp_v2_prekey_lease` | server `fscp_v2/tests.rs`; client `delivery_tests.rs` | `lease_reserves_exactly_one_published_opk`; `lease_bundle_and_opk_inclusion_verify` | covered |
| `fscp_v2_backup_manifest` | server `lifecycle_tests.rs`; client `backup_tests.rs` | `key_backup_cas_and_manifest_roundtrip`; `key_backup_manifest_hash_mismatch_and_below_watermark`; `golden_plaintext_is_canonical_and_commits_the_epoch_set`; `m5_same_epoch_set_revision_must_keep_the_same_hash` | covered |
| `fscp_v2_backup_watermark` | client `backup_tests.rs`; server `lifecycle_tests.rs` | `fresh_install_admits_only_watermark_and_current_epoch`; `key_backup_manifest_hash_mismatch_and_below_watermark` | covered |
| `fscp_v2_recovery_records` | server `lifecycle_tests.rs` | `recovery_backup_rotation_and_not_found` | partial: legacy v1 hidden, новая `recoveryKeyId` rotation и no-multiple-records не утверждены |
| `fscp_v2_epoch_binding` | client `dm_envelope_tests.rs`; client `v2/tests.rs` | `envelope_ratchet_round_trip_with_distinct_epochs`; `d36_context_and_header_carry_the_expected_fields` | covered |
| `fscp_v2_session_epoch_state` | client `backup_tests.rs`; client `d2d_tests.rs` | `golden_ratchet_state_and_session_epochs_roundtrip`; `d2d_builds_and_opens_to_the_same_material` | covered |
| `fscp_v2_replay_duplicate_no_compromise` | client `delivery_tests.rs`; client `v2/tests.rs` | `stored_exact_replay_bypasses_every_sender_credential_check`; `superseded_ratchet_key_replay_is_duplicate_without_state_change` | partial: нет литерального 3× цикла |
| `fscp_v2_preview_key_absent` | web `fscp_facade.rs`; notifications `preview_v2_tests.rs` | `a_web_device_bundle_publishes_a_null_preview_key`; `preview_key_null_rotation_and_unknown_are_generic_push` | covered |
| `fscp_v2_first_recovery` | server `lifecycle_tests.rs` | `unlock_complete_first_recovery_creates_the_identity_row`; `unlock_complete_repeat_is_idempotent_and_conflicting_identity_is_rejected` | covered |
| `fscp_v2_self_dm` | core `envelope_tests.rs` + harness golden | `harness_recipient_policy_cases` over self-DM cases `envelope_v2.json:4329` and `:4385` | partial: golden-кейсы есть, именованного теста и `fscp_v2_*` идентификатора нет |
| `fscp_v2_unlock_complete_v2_domain` | core/client `backup_tests.rs` | `unlock_complete_payload_hashes_and_signatures_match_harness` (exact payload with `flora.messaging.unlock-complete.v2`); `golden_unlock_payload_hashes_and_both_signature_halves` | partial: нет negative, где v1 payload отклоняется v2-путём |
| `fscp_v2_d2d_recovery` | client `d2d_tests.rs`; server `lifecycle_tests.rs` | `d2d_builds_and_opens_to_the_same_material`; `d2d_open_rejects_a_version_1_envelope`; `d2d_open_rejects_wrong_user_target_and_request_ids`; `d2d_open_rejects_a_signature_from_another_source`; server `d2d_tampered_signature_is_envelope_invalid` | partial: нет expired-TTL negative |
| `fscp_v2_media` | core `media_tests.rs`; server `fscp_v2/media.rs`; server `http/mod.rs`; TS `media_v2.test.ts` | `constants_and_sizes_match_harness`; `formula_and_kind_caps_match_the_harness`; `chunk_size_other_than_65536_is_malformed`; `media_v2_upload_rejects_bad_chunk_size_before_storage`; `media_v2_upload_rejects_stream_length_mismatch_and_over_cap`; `media_v2_upload_route_is_absent_without_fcs2`; TS `matches the golden stream-length table` | covered |
| `fscp_v2_organizer`, `fscp_v2_organizer_server`, `fscp_v2_organizer_client_verify` | core `organizer_tests.rs`; client `v2/organizer_tests.rs`; server `organizer_v2.rs`; routes_pg | `golden_hybrid_signature_verifies`; `golden_wire_is_accepted_for_every_owner_device`; `owner_and_epoch_mismatches_are_rejected_before_the_signature`; `registry_account_identity_must_match_the_epoch`; `cas_accepts_stored_plus_one_and_conflicts_otherwise` | covered (route test при `FLORA_FCS2_PG=1`) |
| `fscp_v2_preview`, `fscp_v2_preview_server`, `fscp_v2_preview_client_verify` | core `preview_tests.rs`; notifications `preview_v2_tests.rs`; `http/preview_v2.rs` | `aad_digest_preimage_and_signature_match_harness`; `preview_negatives_reject`; `digest_mismatch_registry_key_and_unknown_wire_are_generic_push`; `preview_list_is_empty_without_ports` | covered (client verify = shared `fscp_core`; web preview отсутствует по D28) |
| `fscp_v2_recovery_plaintext` | client `backup_tests.rs` | `golden_recovery_opens_and_reseals`; `recovery_aad_and_wordlist_match_harness` | covered |
| `fscp_v2_signed_prekey_lifetime` | client `delivery_tests.rs` | `signed_pre_key_is_retained_for_the_whole_epoch` | covered |
| `fscp_v2_backup_passphrase` | client `backup_tests.rs` | `golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup` | covered |
| `fscp_v2_normal_epoch_rotation` | server `lifecycle_tests.rs`; client `epoch_rotation_tests.rs` | `golden_normal_rotation_locks_the_old_epoch_and_starts_the_new_one_at_revision_one`; `golden_rotation_request_is_reproduced_exactly`; `a_locked_rotation_requires_the_recovery_session` | covered |
| `fscp_v2_bundle_revision` | server `lifecycle_tests.rs`; client `backup_tests.rs` | `active_bundle_update_requires_stored_plus_one_and_retains_the_previous`; `revision_pin_rejects_a_rollback_within_the_epoch` | covered |
| `fscp_v2_prekey_lease_expiry` | server `fscp_v2/tests.rs`; client `delivery_tests.rs` | `expired_reserved_lease_is_discarded_and_the_next_lease_uses_another_opk`; `stale_idempotency_key_after_expiry_is_rejected`; `lease_expiry_owner_and_inclusion_negatives` | covered |
| `fscp_v2_backup_merge` | client `backup_tests.rs` | `multi_device_merge_copies_foreign_sessions_and_updates_own`; `merge_union_bumps_the_epoch_set_revision`; `merge_duplicate_epoch_material_must_be_byte_equal`; `merge_is_order_independent` | covered |
| `fscp_v2_backup_limits` | client `backup_tests.rs`; core `backup_tests.rs` | `golden_limits_match_the_constants`; `encoded_session_cap_is_96_kib`; `epoch_and_plaintext_caps_are_4_and_8_mib`; `outer_record_cap_is_12_mib` | covered |
| `fscp_v2_put_key_backup_identity` | server `lifecycle_tests.rs` | `key_backup_identity_conflict_and_epoch_mismatch`; `key_backup_rejects_version_kdf_and_foreign_user` | covered |
| `fscp_v2_post_epochs_signature` | server `lifecycle_tests.rs`; client `epoch_rotation_tests.rs` | `epoch_bundle_must_bind_to_the_requested_identity_and_revision`; `golden_normal_rotation_request_carries_no_v1_identity_fields`; `golden_bundle_is_reproduced_byte_for_byte_from_the_vector_seeds` | covered |
| `fscp_v2_unlock_payload_encoding` | core `backup_tests.rs`; client `backup_tests.rs` | `unlock_complete_payload_hashes_and_signatures_match_harness` (exact pipe-separated payload, 11 separators); `unlock_payload_must_bind_the_outer_key_backup` | covered |
| `fscp_v2_optional_field_presence` | client `epoch_bootstrap_tests.rs` | `both_optional_fields_are_sent_together_from_the_plan`; `a_locked_bootstrap_sends_the_recovery_session_but_no_step_up` | covered |
| `fscp_v2_preview_pad` | core `preview_tests.rs` | `pad_buckets_match_harness` | covered |

## 3. Gaps by owning task

### `FCS2-2`

GAP не выявлен. Крипто- и сессионные домены (`pqxdh`, `ratchet`, `session establishment`, `KAT`) покрыты именами тестов и harness golden. Остаточный риск: simultaneous/crossed handshake проверен на уровне registry двух направленных сессий (`peer_sessions_prefer_the_smallest_ready_session_id`), отдельного crossed-handshake E2E нет; это кандидат на усиление, не GAP.

### `FCS2-3a-2`

- `recovery watermark`: **GAP**. Ветка `RecoveryBackupRevisionBelowWatermark` и `primary_key_epoch_id != current primary` есть в `flora_messaging/src/application/fscp_v2/backup.rs:311`, но ни один тест её не исполняет. `recovery_backup_rotation_and_not_found` покрывает только `revision != stored + 1`, not-found и `version: 1`.
- `current recovery record`: **partial**. Нет ротации на новый `recoveryKeyId` с `revision + 1`, нет сокрытия legacy v1 записи, нет утверждения об отсутствии нескольких v2 records.
- `fscp_v2_wire_validator_v1`: **partial**. Поведение §7 покрыто серверными тестами и exact-code тестами contracts, но вектора с этим именем нет; `documents/test-vectors/fscp-wire-validator-v1.json` остаётся v1-артефактом.
- `self-copy count`, `self-DM`: **partial**. Golden-кейсы `32 recipients with the sending device`, `31 recipients without the sending device`, `self-DM with every device`, `self-DM without the sending device` исполняются `harness_recipient_policy_cases`, но отдельного теста с именем домена и `fscp_v2_*` идентификатора нет.
- `D2D v2` (TTL), `fscp_v2_prekey_lease_snapshot` (empty-pool signature): **partial**; серверная половина этих negative относится к этой задаче, клиентская проверка lease описана в `FCS2-3b-2`.

### `FCS2-3b-2`

- `client verify order`: **GAP**. Нет теста, который утверждает порядок bundle/account/signature verify до unwrap и отсутствие расхода OPK при невалидной подписи.
- `fscp_v2_lease_bundle_identity`: **partial**. Проверки `IdentityRebind`, `DeviceKeyIdMismatch`, `UserMismatch`, `DeviceMismatch` есть, но нет утверждения «abort before Encaps, no OPK consumed» в вызывающем пути.
- `fscp_v2_bundle_identity_rebind`: **partial**. Rebind-reject и key-change warning есть; verified/safety reset проверен отдельно (`safety_number_v2_verification_resets_on_a_changed_number`), но не в одном flow с rebind.
- `fscp_v2_unlock_complete_backup_binding`: **partial**. Нет явных swap для `backupKeyId` и `epochSetRevision`.
- `replay duplicate no-compromise`: **partial**. Утверждения «no compromise / no mismatch increment» есть, литерального 3× exact replay нет.
- `fscp_v2_unlock_complete_v2_domain`: **partial**. Payload совпадает с golden побайтно, но negative «v1 payload для v2 отклоняется» отсутствует.

### `FCS2-4a`

GAP не выявлен. Media plaintext, `fscp_v2_media`, preview codec/verify, preview server service и preview routes покрыты. Остаточный риск: preview client verify живёт в общем `fscp_core`; отдельный native preview surface test отсутствует, web preview отсутствует по D28.

### `FCS2-4c`

- `organizer/organizer server/client verify`: **partial** только по форме доказательства. Application-level тесты безусловны, но `organizer_v2_routes_pg.rs` исполняется лишь при `FLORA_FCS2_PG=1`; без флага route-evidence вакуумна и должна быть зафиксирована в `FCS2-6` evidence.
- Franking: пост-G2 по D68; векторов в G1 нет, это не GAP.

### `FCS2-3a-3`

GAP не выявлен. Normal rotation и watermark покрыты golden-тестами сервера и клиента (`golden_normal_rotation_locks_the_old_epoch_and_starts_the_new_one_at_revision_one`, `golden_bundle_is_reproduced_byte_for_byte_from_the_vector_seeds`, `fresh_install_admits_only_watermark_and_current_epoch`).

## 4. Proposed bounded follow-up slices

### `FCS2-6-A`: recovery server negatives

- Zone: `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/lifecycle_tests.rs` (tests only).
- DoD: тесты утверждают `RecoveryBackupRevisionBelowWatermark` для revision ниже watermark, `RecoveryBackupEpochMismatch` для `primaryKeyEpochId != current primary`, успешную ротацию на новый `recoveryKeyId` с `revision + 1`, `RecoveryBackupNotFound` для старого id, сокрытие legacy v1 записи и отсутствие второй v2 записи; запись не создаётся на отказе.
- Gate: `cargo test -p flora-messaging`; `cargo clippy -p flora-messaging --all-targets -- -D warnings`.

### `FCS2-6-B`: client verify order and lease abort

- Zone: `products/fscp/crates/fscp_client/src/v2/delivery_tests.rs`, `products/fscp/crates/fscp_client/src/v2/tests.rs` (tests only).
- DoD: тест утверждает, что bundle/account/hybrid signature verify происходит до unwrap и KEM decapsulation; невалидная подпись оставляет OPK нерасходованным; lease чужого устройства прерывает flow до Encaps и не расходует OPK.
- Gate: `cargo test -p fscp-client`; `cargo clippy -p fscp-client --all-targets -- -D warnings`.

### `FCS2-6-C`: rebind/reset and unlock binding negatives

- Zone: `products/fscp/crates/fscp_client/src/v2/delivery_tests.rs`, `products/fscp/crates/fscp_client/src/v2/backup_tests.rs`, `products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs` (tests only).
- DoD: один flow доказывает rebind → `envelope_rejected` + key-change warning + verified/safety reset; unlock binding swap-негативы покрывают `backupKeyId`, `epochSetRevision`, `epochSetHashBase64Url`; v1 payload отклоняется на v2-пути.
- Gate: `cargo test -p fscp-client`; `cargo test -p flora-client-web --features fcs2`; `cargo clippy -p fscp-client -p flora-client-web --all-targets -- -D warnings`.

### `FCS2-6-D`: D2D TTL and lease snapshot negatives

- Zone: `products/fscp/crates/fscp_client/src/v2/d2d_tests.rs`, `products/fscp/crates/fscp_client/src/v2/delivery_tests.rs`, `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/tests.rs`, `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/lifecycle_tests.rs` (tests only).
- DoD: истёкший D2D TTL даёт типизированный отказ и не применяет material; empty-pool snapshot signature отклоняется; OPK не расходуется; повторные негативы не пишут состояние.
- Gate: `cargo test -p fscp-client -p flora-messaging`; `cargo clippy -p fscp-client -p flora-messaging --all-targets -- -D warnings`.

### `FCS2-6-E`: identifier-to-test binding manifest

- Zone: `products/fscp/crates/fscp_client/src/v2/` (new test-only manifest test), `tools/fscp_harness/goldens/` (read-only).
- DoD: исполняемый тест содержит таблицу «имя `fscp_v2_*` → тест-файл и функция → golden-файл» для каждого имени из §2 и §2.1; отсутствующее имя, файл или функция валят тест; fitted vectors запрещены.
- Gate: `cargo test -p fscp-client fcs2_vector_manifest`; `node tools/doc_lint.mjs`.

### `FCS2-6-F`: named recipient-policy tests

- Zone: `products/fscp/crates/fscp_core/src/v2/envelope_tests.rs` (tests only).
- DoD: именованные тесты утверждают 32 recipients с self-copy (`ok`), 31 без self-copy (`ok`), missing self-copy → `recipients_incomplete`, self-DM с ровно одним sending-device entry (`ok`) и self-DM без него → `recipients_incomplete`; тесты ссылаются на golden-кейсы `envelope_v2.json`.
- Gate: `cargo test -p fscp-core`; `cargo clippy -p fscp-core --all-targets -- -D warnings`.

## 5. Explicit non-claims

- Консолидированные v2-векторы не заморожены: `documents/test-vectors/**` не изменялся, новые векторы не генерировались.
- CI не объявляется зелёным: прогонялись только `node tools/doc_lint.mjs` и `node tools/check_path_names.mjs`; Rust/TS тесты не исполнялись.
- Differential и независимость harness не перепроверялись: прочитан `tools/fscp_harness/provenance.json`, golden-файлы не регенерировались.
- Post-G2 домены (группы, franking receipt/server keys, D2D subset transfer) не оцениваются как G1-пробелы; их отсутствие ожидаемо по D17/D64/D67/D68.
- Замороженные исторические v1-векторы и `fscp-hybrid-kem-v2draft-v1` не аудировались.
- `covered` означает наличие указываемого теста или именованного golden-кейса, а не полноту всех негативов §17; недобор негативов вынесен в `partial`.
- Никакие тесты не удалялись, не подгонялись и не ослаблялись; аудит не является `FCS2-6` и не заменяет его gate.

## 6. Execution delta (waves 113–114, 2026-12-09)

Статусы §2–§3 — снимок волны 112; ниже только изменения после него.

| Item | After | Evidence |
| --- | --- | --- |
| `recovery watermark` | covered | `recovery_revision_below_watermark_is_rejected_without_a_write`, `recovery_primary_epoch_mismatch_is_rejected_without_a_write`, `recovery_rotation_to_a_new_key_id_keeps_one_v2_record` (`lifecycle_tests.rs`) |
| `client verify order` | covered | `invalid_sender_signature_is_rejected_before_unwrap_and_consumes_no_opk`, `bundle_identity_mismatch_is_rejected_before_unwrap`, `foreign_lease_aborts_before_encapsulation_and_consumes_no_opk` (`delivery_tests.rs`) |
| `fscp_v2_bundle_identity_rebind` | covered | `rebind_flow_rejects_the_envelope_and_resets_the_verified_safety_state` (`delivery_tests.rs`); typed code is `identity_rebind` |
| `fscp_v2_unlock_complete_backup_binding` | covered | swap negatives for `backupKeyId`/`epochSetRevision`; v1 payload rejected as `BackupBinding` (`backup_tests.rs`) |
| `fscp_v2_prekey_lease_snapshot` | covered (empty-pool) | `empty_opk_pool_snapshot_is_rejected_before_encapsulation` (`d2d_tests.rs`) |
| `D2D v2` TTL (server) | covered | `server_expired_d2d_envelope_is_rejected_without_writing` (`lifecycle_tests.rs`) |
| `D2D v2` TTL (client) | covered | `d2d_client_expiry_rejects_at_and_after_the_boundary`, `d2d_client_expiry_opens_one_second_before_the_boundary`, `d2d_client_expiry_is_checked_before_the_envelope_is_parsed` (`d2d_tests.rs`, 119a); host parses `stored.expires_at` and rejects with typed `D2dRecoveryError::Expired` before any vault write (`v2_d2d` tests) |
| `self-copy count` | covered | `fscp_v2_self_copy_count_accepts_32_recipients_with_the_sending_device`, `..._accepts_31_recipients_without_the_sending_device`, `..._rejects_a_missing_self_copy` (core `envelope_tests.rs`, `envelope_v2.json` cases) |
| `self-DM` / `fscp_v2_self_dm` | covered | `fscp_v2_self_dm_accepts_every_device_including_the_sender`, `fscp_v2_self_dm_rejects_a_set_without_the_sending_device` (core `envelope_tests.rs`) |
| `replay duplicate no-compromise` / `fscp_v2_replay_duplicate_no_compromise` | covered | `fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays` (client `delivery_tests.rs`): literal 3× `ExactStoredReplay`, emit flags stay false, stored result byte-identical, fresh-key positive control; host-store 3× — `fscp_v2_replay_duplicate_no_compromise_host_store_three_exact_replays_change_nothing` (119b), session/replay/outbox byte-identical after each pass |
| `FCS2-6-E` manifest | done | `products/fscp/crates/fscp_client/src/v2/vector_manifest_tests.rs`: 93 identifiers from §2/§2.1 → repo-relative test file + real function + golden (12 bound); missing/duplicate identifier, missing file/function/golden fails; no goldens added or edited |
| `client verify order` e2e | covered | host `flora_client_fscp`: `host_receive_verifies_the_sender_signature_before_any_session_access` (both hybrid halves, exact `Envelope(Core(SignatureRejected))`, zero session reads/writes/stored writes, unchanged record, positive control), `host_first_contact_verifies_the_sender_signature_before_any_session_write` (zero session read/write, one-session positive control) |
| `current recovery record` pre-check | covered (service level) | `recovery_pre_check_revision_below_watermark_rejects_before_any_store_write`, `recovery_pre_check_primary_epoch_mismatch_rejects_before_any_store_write`, `recovery_pre_check_first_revision_reaches_the_store_with_the_body_fields` (recording store double returns `Written` unconditionally; zero write attempts on rejects) |
| `fscp_v2_wire_validator_v1` | covered | artifact `documents/test-vectors/fscp_v2_wire_validator_v1.json` (56 cases, `{httpStatus, code}` only) generated from `tools/fscp_harness/wire_validator.py`; consumer `fscp_v2/vector_tests.rs::fscp_v2_wire_validator_v1_artifact_cases_match_the_server_codes` runs all 56 cases |
| `fscp_v2_lease_bundle_identity` | covered | caller-path abort before Encapsulation with zero OPK consumed: `foreign_lease_aborts_before_encapsulation_and_consumes_no_opk` (113b); identity mismatch variants covered separately |
| `fscp_v2_unlock_complete_v2_domain` | covered | v1 payload rejected on the v2 path as `UnlockCompleteError::BackupBinding`: `unlock_payload_must_bind_the_outer_key_backup` (114a) |
| `fscp_v2_message_replay_epoch` server `pending` | covered | `pending_sender_exact_replay_returns_the_stored_result_without_state_change` (server `tests.rs`, 119c): exact replay returns stored result before registry/freshness/OPK checks; different wire → 409; fresh pending wire → malformed; state equal |

Still open from §3–§4: `current recovery record` legacy v1 hiding (PG-fixture-only), organizer route PG evidence (env-gated). Consolidated vectors remain unfrozen.

Gates of waves 113–116: `fscp-client --features fcs2` 536/0 (default 361/0); `fscp-core --features fcs2` 99/0 (default 48/0); `flora-client-fscp --features fcs2` 285/0; `flora-messaging --features fcs2` 272/0 (default 107/0); clippy all six profiles 0; `cargo fmt --all --check`; doc-lint 154/0; paths 3525/0.

Wave 117 workspace sweep: `cargo test --workspace` 3185/0/7 ignored; `cargo clippy --workspace --all-targets -- -D warnings` 0; `pwsh ./tools/validate_architecture_rust.ps1` 79 crates pass; `npm run typecheck`/`lint`/`test` green (2574/0/5 skipped); `cargo deny check` initially failed on RUSTSEC-2026-0649/0650/0659 in `serde_json 1.0.150`, fixed by `cargo update -p serde_json` → 1.0.157 and rechecked (`advisories ok, bans ok, licenses ok, sources ok`); workspace tests/clippy re-run after the bump. FFI/wasm/budgets remain environment-gated.

Wave 118 wire-validator artifact: harness self-test 637 checks; `flora-messaging --features fcs2` 273/0 (default 107/0); artifact and golden regenerate byte-identically; manifest 2/0; doc-lint 156/0; paths 3532/0; purity 133/0.

## 7. Delta waves 117–138 (2026-12-11)

Статусы §2–§3: снимок волны 112; §6: дельта волн 113–119. Ниже датированная дельта волн 117–138; исторические секции не переписаны. Строки 113a/116a–c повторены для самодостаточности дельты; их первичная запись: §6. Источник: журнал [`implementation_plan.md`](implementation_plan.md), волны 117–138, и прогоны, названные в строках.

| Item | After | Evidence |
| --- | --- | --- |
| `fscp_v2_wire_validator_v1` | covered (frozen) | Wave 118: artifact `documents/test-vectors/fscp_v2_wire_validator_v1.json` (56 cases, only `{httpStatus, code}`), generated by `tools/fscp_harness/wire_validator.py`; byte-identical rerun; consumer `vector_tests.rs::fscp_v2_wire_validator_v1_artifact_cases_match_the_server_codes` 56/56. D71 (2026-12-10) fixes the `vectorId` and freezes the artifact at 3 847 014 B, SHA-256 `580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25`; freeze covers this server-validator golden only. |
| `D2D v2` client TTL | covered | 119a: `d2d_client_expiry_rejects_at_and_after_the_boundary`, `d2d_client_expiry_opens_one_second_before_the_boundary`, `d2d_client_expiry_is_checked_before_the_envelope_is_parsed` (client `d2d_tests.rs`); host parses `stored.expires_at` and rejects with typed `D2dRecoveryError::Expired` before any vault write (`v2_d2d.rs` tests). |
| `replay duplicate no-compromise`, `fscp_v2_replay_duplicate_no_compromise` | covered | 115c: `fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays` (client `delivery_tests.rs`); 119b: `fscp_v2_replay_duplicate_no_compromise_host_store_three_exact_replays_change_nothing` (host `v2_session_receive.rs`): three literal exact replays on one persisted store, session/replay/outbox byte-identical after each pass, fresh-wire positive control. |
| `fscp_v2_message_replay_epoch` server `pending` | covered | 119c: `pending_sender_exact_replay_returns_the_stored_result_without_state_change` (server `tests.rs`): stored result before registry/freshness/OPK; different wire → 409; fresh pending wire → malformed; state equal. |
| `client verify order` (host e2e) | covered | 116a: `host_receive_verifies_the_sender_signature_before_any_session_access`; 116b: `host_first_contact_verifies_the_sender_signature_before_any_session_write` (`flora_client_fscp/tests/`): both hybrid halves, zero session reads/writes, positive control. |
| `recovery watermark`, `current recovery record` pre-check | covered | 113a: `recovery_revision_below_watermark_is_rejected_without_a_write`, `recovery_primary_epoch_mismatch_is_rejected_without_a_write`, `recovery_rotation_to_a_new_key_id_keeps_one_v2_record`; 116c: `recovery_pre_check_revision_below_watermark_rejects_before_any_store_write`, `recovery_pre_check_primary_epoch_mismatch_rejects_before_any_store_write`, `recovery_pre_check_first_revision_reaches_the_store_with_the_body_fields` (zero write attempts on rejects). Legacy v1 hidden remains PG-only. |
| `fscp_v2_unlock_complete_v2_domain`, `fscp_v2_lease_bundle_identity` | covered | 114a: v1 payload rejected on the v2 path as `UnlockCompleteError::BackupBinding` (`unlock_payload_must_bind_the_outer_key_backup`); 113b: `foreign_lease_aborts_before_encapsulation_and_consumes_no_opk`; reclassified after 117a. |
| `self-copy count`, `self-DM`, `fscp_v2_self_dm` | covered | 115b: named recipient-policy tests in core `envelope_tests.rs` (`fscp_v2_self_copy_count_accepts_32_recipients_with_the_sending_device`, `..._accepts_31_recipients_without_the_sending_device`, `..._rejects_a_missing_self_copy`, `fscp_v2_self_dm_accepts_every_device_including_the_sender`, `fscp_v2_self_dm_rejects_a_set_without_the_sending_device`). |
| `fscp_v2_prekey_lease_snapshot` | covered (empty pool) | 114b: `empty_opk_pool_snapshot_is_rejected_before_encapsulation` (`d2d_tests.rs`). |
| `organizer/organizer server/client verify`, `fscp_v2_organizer*` | env-gated | Application-level tests are unconditional; `organizer_v2_routes_pg.rs::cas_accepts_stored_plus_one_and_conflicts_otherwise` runs only with `FLORA_FCS2_PG=1`; PG suites were not part of the wave 117–139 gates. |
| `fscp_v2_d2d_subset_transfer` | partial | G1/G2 multi-subset rejection covered; transfer/completion/partial-failure/TTL remain post-G2 (D64/D67). |

Статусы после дельты: 85 covered / 3 partial / 2 env-gated / 0 open (90 строк). Partial: `current recovery record` и `fscp_v2_recovery_records` (только legacy v1 hiding, PG-only), `fscp_v2_d2d_subset_transfer` (post-G2). Env-gated (2 строки): `organizer/organizer server/client verify` и `fscp_v2_organizer`, `fscp_v2_organizer_server`, `fscp_v2_organizer_client_verify` (route-level PG evidence). Open GAP нет.

Вне ledger: волны 120–123 расширили CI fcs2-профиль до 12 пакетов (host `flora-api`/`flora-social` включены); волны 128–138 добавили срезы `FCS2-5a`/`FCS2-5b` (checked receive, anchors, preview, mobile safety service) и не добавили FCS2-6-векторов. Freeze по D71 покрывает только server-validator golden; консолидированный набор v2-векторов не заморожен. `FCS2-6` остаётся открытым: он зависит от `FCS2-5a`/`FCS2-5b`, PG-only доказательств и post-G2 subset transfer.

Гейты дельты: wave 118: `flora-messaging --features fcs2` 273/0, artifact rerun byte-identical, doc-lint 156/0, paths 3532/0; wave 138: mobile 1636/0 (142 files), paths 3554/0, doc-lint 157/0; wave 139 baseline и 139b: fmt pass, workspace clippy 0 (default/fcs2), workspace tests **3201/0/7 и 4020/0/7** (284 binaries), deny ok, architecture 79 crates, purity 3/133/0, feature map 5 features / 4+4 profiles, chat-fscp 71+274/0, ts-allowlist 5/5, apps/web 497/0, mobile 1636/0. Полные числа: evidence §6.1.

Non-claims: §7 не переклассифицирует строки без именованного теста, не объявляет CI зелёным и не закрывает `FCS2-6`.

**Delta 2026-12-12 (wave 147).** Добавлен тест-пин целостности 14 harness-goldens: `fcs2_golden_digests_match_the_integrity_pin` в `vector_manifest_tests.rs` (per-file SHA-256 LF-формы + агрегат `ae88c7d7d91b49a8e61ec2e564e2278bad5a4b8c9f6cbcafe75716603643f978`). Новые байты, файлы и `D` не создавались; freeze консолидированного набора не объявлен; существующие 93 записи манифеста не переклассифицированы. Уточнение к §6: манифест привязывает 93 идентификатора и 13 golden (утверждение «golden (12 bound)» в §6 устарело; 14-й golden `ids_v2.json` не назван ни одним идентификатором).
