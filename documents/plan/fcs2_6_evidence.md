# FCS2-6 evidence — консолидированные v2-векторы и тесты

Статус: evidence-запись; **не** закрытие `FCS2-6`. Дата обновления: 2026-12-11; исходный снимок: 2026-12-09. Дерево: HEAD `e3b3f3cc` (волна 137) плюс незакоммиченные волна 138 и финальные dependency patch-bumps (`Cargo.lock`: `ecdsa 0.17.1`, `lettre 0.11.26`, `email-encoding 0.4.4`); волны 119–137 вошли в историю HEAD. Журнал волн 117–139: [`implementation_plan.md`](implementation_plan.md); дельта аудита: [`fcs2_6_vectors_audit.md`](fcs2_6_vectors_audit.md) §7. `FCS2-6` остаётся открытым (§7).

Все числа исторического снимка (2026-12-09): из журнала исполнения ([`implementation_plan.md`](implementation_plan.md), волны 112–122) или из прогонов, перечисленных в §6; актуальные числа на 2026-12-11: в §6.1. Ни один Rust/TS набор не исполнялся специально для этого документа; тесты, добавленные волнами 113–119, проверены по исходникам read-only, их имена и файлы совпадают с журналом; гейты 2026-12-11 взяты из baseline волны 139.

## 1. Scope and method

### 1.1. Что такое FCS2-6

`FCS2-6` — задача «v2 vectors/tests» из §10A.1: консолидированные v2 golden/negative/differential. Spec-derived golden замораживаются в owning-задачах (`FCS2-2`, `FCS2-3a-2`, `FCS2-3b-2`, `FCS2-4a`, `FCS2-4c`); задача зависит от `FCS2-5a`/`FCS2-5b` — консолидированные векторы исполняются после web/mobile wiring. Группы исключены (D17); franking receipt/disclosure — post-G2 (D68); v1-векторы — frozen historical; fitted/deleted/weakened tests запрещены.

Строка §10A.1 перечисляет домены: `wordlist`, `epochSetHash`, `ratchetState`, `backup-coverage`; `epoch binding`, `safety number both identities`, `session epoch state`, `replay duplicate no-compromise`, `stale exact replay`, `previewKey null`, `first-recovery`; `device bundle signature`, `media plaintext`, `canonical Unicode`, `self-copy count`, `old-epoch negative`; `session establishment`, `new-account init`, `current recovery record`; `approve v2`, `D2D v2`; `fscp_v2_wire_validator_v1`, `fscp_v2_prekey_lease_snapshot`, `fscp_v2_bundle_revision_inflight`, `fscp_v2_unlock_complete_backup_binding`, `fscp_v2_message_replay`, `fscp_v2_message_replay_epoch`, `fscp_v2_unlock_complete`, `KDF input/AAD metadata`, `wordlist AAD`, `client verify order`; `preview`/`preview server`/`preview client verify`, `organizer`/`organizer server`/`organizer client verify`; `cutover bootstrap`, `recovery watermark`, `enrollment (pending/active)`, `pre-key lease`/`lease owner`, `backup watermark`/`revision conflict`, `lost-response exact-wire retry`, `self-DM`, `fscp_v2_bundle_identity_rebind`, `fscp_v2_lease_bundle_identity`, `fscp_v2_recipients_incomplete`, `fscp_v2_limits_basis`, `fscp_v2_skipped_cap`, `fscp_v2_d2d_envelope_limit`, `fscp_v2_backup_budget_prune`, `fscp_v2_prekey_lease_request`, `fscp_v2_d2d_subset_transfer` (post-G2, D67); safety-number user/epoch binding, backup revision rollback/fresh-install watermark, recipients overflow, non-canonical date/padding negatives.

Проверка задачи (§10A.1): CI green; v2 vectors; server validator golden; exact AAD/signature/preimage domain + `conversationUuid` + `deviceKeyId`/`senderKeyId` derivation golden; historical hash check; no v1 test imports в v2-путях; no production `fscp-hybrid-kem-v2draft-v1` consumer; golden provenance (independent harness before implementation); `npm run doc:lint`.

Волны 113–116 — bounded follow-up слайсы аудита (его §4), tests-only. Они закрывают часть пробелов, но не являются консолидированным векторным артефактом и не замораживают векторы.

### 1.2. Источники

- [`implementation_plan.md`](implementation_plan.md): §10A.1 строка `FCS2-6`; §10A.4 `FCS2-G1`; §10A.5 правила заморозки; Execution log, волны 112–116 (launch/acceptance).
- [`fcs2_6_vectors_audit.md`](fcs2_6_vectors_audit.md): §1 метод, §2/§2.1 покрытие, §3 пробелы по owning task, §4 слайсы, §5 non-claims, §6 execution delta (волны 113–116).
- [`fcs2_5b_evidence.md`](fcs2_5b_evidence.md): стиль evidence-записи (шапка, scope, gates, residual, non-claims).
- [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md): §7 — локальный PG-прогон organizer 2/2 и состояние G1; используется только для residual-класса, не как гейт этой записи.
- [`../security/fscp_v2.md`](../security/fscp_v2.md): §16/§17 — нормативные имена и границы доменов.
- Исходники тестов (read-only) — по alias-таблице §1.3; `tools/fscp_harness/goldens/*.json` — read-only; `documents/test-vectors/**` не читался как источник новых утверждений.

### 1.3. Метод и статусы

Аудит статический (волна 112) и не исполнял наборы; §6 аудита — дельта после волн 113–116. Эта запись применяет §6 к §2/§2.1 и не переписывает аудит.

Строк в ledger — 90: 53 пункта §2 и 37 строк §2.1. Сгруппированные строки аудита (`preview/preview server/client verify`, `organizer/organizer server/client verify`, `fscp_v2_backup`/`fscp_v2_recovery`) сохранены одной строкой, как их определяет аудит: §17 задаёт один домен с несколькими поверхностями. Вместе строки покрывают 93 идентификатора, которые перечисляет исполняемый манифест `client/manifest`; манифест проверяет, что для каждого идентификатора существует repo-relative файл и функция (и golden, где аудит его называет). Прогон манифеста: `fcs2_vector_manifest` 2/0 (волна 115a), затем в составе `fscp-client` 536/0 (волны 115–116).

Статусы:

- `covered` — есть указываемый тест/именованный golden-кейс; поведение исполнялось в прогонах волн 113–116 или в гейте owning-задачи, на который ссылается аудит.
- `partial` — домен покрыт частично; в колонке residual — точный остаток.
- `env-gated` — покрытие существует, но часть доказательства исполняется только при заданном окружении/флаге.
- `open` — покрытия нет; в этом срезе таких строк нет (два бывших GAP закрыты волнами 113–116).

Правило консервативности: если §6 не переклассифицировал строку, её статус остаётся аудиторским, даже когда тест волн 113–116 совпадает с заявленным пробелом; такой случай отмечен в строке как кандидат на переклассификацию. Это исключает «изобретённое» покрытие.

Alias-таблица (repo-relative от корня репозитория):

| Alias | Path |
| --- | --- |
| `core/backup` | `products/fscp/crates/fscp_core/src/v2/backup_tests.rs` |
| `core/envelope` | `products/fscp/crates/fscp_core/src/v2/envelope_tests.rs` |
| `core/media` | `products/fscp/crates/fscp_core/src/v2/media_tests.rs` |
| `core/organizer` | `products/fscp/crates/fscp_core/src/v2/organizer_tests.rs` |
| `core/preview` | `products/fscp/crates/fscp_core/src/v2/preview_tests.rs` |
| `core/d2d` | `products/fscp/crates/fscp_core/src/v2/d2d_tests.rs` |
| `core/v2` | `products/fscp/crates/fscp_core/src/v2/tests.rs` |
| `client/backup` | `products/fscp/crates/fscp_client/src/v2/backup_tests.rs` |
| `client/delivery` | `products/fscp/crates/fscp_client/src/v2/delivery_tests.rs` |
| `client/d2d` | `products/fscp/crates/fscp_client/src/v2/d2d_tests.rs` |
| `client/dm_envelope` | `products/fscp/crates/fscp_client/src/v2/dm_envelope_tests.rs` |
| `client/epoch_bootstrap` | `products/fscp/crates/fscp_client/src/v2/epoch_bootstrap_tests.rs` |
| `client/epoch_rotation` | `products/fscp/crates/fscp_client/src/v2/epoch_rotation_tests.rs` |
| `client/organizer` | `products/fscp/crates/fscp_client/src/v2/organizer_tests.rs` |
| `client/v2` | `products/fscp/crates/fscp_client/src/v2/tests.rs` |
| `client/manifest` | `products/fscp/crates/fscp_client/src/v2/vector_manifest_tests.rs` |
| `server/v2` | `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/tests.rs` |
| `server/lifecycle` | `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/lifecycle_tests.rs` |
| `contracts/v2` | `products/flora_social/crates/modules/flora_messaging_contracts/src/fscp_v2/tests.rs` |
| `notifications/preview` | `products/flora_social/crates/modules/flora_notifications/src/application/preview_v2_tests.rs` |
| `notifications/http` | `products/flora_social/crates/modules/flora_notifications/src/http/preview_v2.rs` |
| `organizer/app` | `products/flora_social/crates/modules/flora_chat_organizer/src/application/organizer_v2.rs` |
| `organizer/routes_pg` | `products/flora_social/crates/modules/flora_chat_organizer/tests/organizer_v2_routes_pg.rs` |
| `web/facade` | `products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs` |
| `host/receive` | `products/flora_client/crates/flora_client_fscp/tests/v2_session_receive.rs` |
| `host/first_contact` | `products/flora_client/crates/flora_client_fscp/tests/v2_first_contact.rs` |
| `host/establish` | `products/flora_client/crates/flora_client_fscp/tests/v2_session_establish.rs` |
| `web/v2_facade_tests` | `products/flora_client/crates/flora_client_web/tests/fscp_v2_facade.rs` |
| `bridge/lib` | `products/flora_client/crates/flora_client_bridge_contracts/src/lib.rs` |
| `messaging/http` | `products/flora_social/crates/modules/flora_messaging/src/http/mod.rs` |
| `ts/media` | `products/fscp/ts/src/media_v2.test.ts` |
| `harness/envelope` | `tools/fscp_harness/goldens/envelope_v2.json` |
| `harness/backup` | `tools/fscp_harness/goldens/backup_v2.json` |
| `harness/canonical` | `tools/fscp_harness/goldens/canonical_v2.json` |
| `harness/pqxdh` | `tools/fscp_harness/goldens/pqxdh_v2.json` |
| `harness/ratchet` | `tools/fscp_harness/goldens/ratchet_v2.json` |
| `harness/safety` | `tools/fscp_harness/goldens/safety_number_v2.json` |

### 1.4. Что этот документ не делает

- Не объявляет `FCS2-6` закрытым и не заменяет его gate.
- Не замораживает консолидированные v2-векторы и не создаёт артефакты `documents/test-vectors/**`.
- Не объявляет CI зелёным: прогоны ограничены перечисленным в §6.
- Не является `FCS2-G1`/`FCS2-G2` и внешним аудитом `FCS2-7b`.
- Не переписывает аудит/план и не меняет код, тесты, голдены или манифесты.
- `covered` здесь означает наличие указываемого теста/именованного golden-кейса, а не полноту всех негативов §17; недобор негативов вынесен в `partial`.

## 2. Status ledger

Статусы — после §6 аудита (волны 113–116). Ссылка вида `alias::function` указывает тест; `alias` раскрывается в §1.3. Для `partial`/`env-gated` причина остатка — в последней колонке и в §5.

### 2.1. Пункты `FCS2-6` из §10A.1 (53 строки)

| Идентификатор | Статус | Покрывающий тест (файл::функция) или точная причина | Residual class |
| --- | --- | --- | --- |
| `wordlist` | covered | `client/backup::wordlist_is_bip39_english_in_dictionary_order`; `client/backup::generated_phrase_is_24_words_with_a_valid_checksum`; `client/backup::phrase_validation_rejects_empty_wrong_count_and_foreign_words`; `core/backup::recovery_aad_and_wordlist_match_harness` | — |
| `epochSetHash` | covered | `core/backup::epoch_set_commitment_matches_harness`; `client/backup::golden_plaintext_is_canonical_and_commits_the_epoch_set`; `client/epoch_rotation::golden_epoch_set_hash_is_the_plaintext_commitment`; `server/lifecycle::m5_same_epoch_set_revision_must_keep_the_same_hash` | — |
| `ratchetState` | covered | `core/backup::ratchet_state_skipped_cap_and_canonical_form`; `client/backup::golden_ratchet_state_and_session_epochs_roundtrip`; `client/dm_envelope::ratchet_state_boundaries` | — |
| `backup-coverage` | covered | `client/backup::build_surface_covers_exactly_the_spec_fields` (точные наборы epoch/session key; запрет `organizer`, `senderKey`, `senderKeyId`, `bodyKey`, `preKey`, `signedPreKey`, `oneTimePreKey`) | — |
| `epoch binding` | covered | `client/dm_envelope::envelope_ratchet_round_trip_with_distinct_epochs`; `client/v2::d36_context_and_header_carry_the_expected_fields`; `server/v2::recipient_device_key_id_must_bind_to_the_active_epoch_device` | — |
| `safety number both identities` | covered | `web/facade::safety_number_v2_binds_both_identity_pairs`; `client/dm_envelope::harness_safety_number_matches` | — |
| `session epoch state` | covered | `client/backup::golden_ratchet_state_and_session_epochs_roundtrip`; `client/d2d::d2d_builds_and_opens_to_the_same_material` | — |
| `replay duplicate no-compromise` | covered | `client/delivery::fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays` (3× `ExactStoredReplay`, emit flags false, byte-identical stored result, fresh-key control); `client/delivery::stored_exact_replay_bypasses_every_sender_credential_check` | — |
| `stale exact replay` | covered | `server/v2::exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; `client/dm_envelope::replay_and_freshness_classification` | — |
| `previewKey null` | covered | `notifications/preview::preview_key_null_rotation_and_unknown_are_generic_push`; `web/facade::a_web_device_bundle_publishes_a_null_preview_key`; `client/delivery::pending_shape_validates_the_preview_key_object` | — |
| `first-recovery` | covered | `server/lifecycle::unlock_complete_first_recovery_creates_the_identity_row`; `server/lifecycle::unlock_complete_repeat_is_idempotent_and_conflicting_identity_is_rejected` | — |
| `device bundle signature` | covered | `client/v2::active_bundle_verification_and_one_time_pre_key_selection`; `client/delivery::pending_signature_is_bound_to_the_pending_preimage`; `server/v2::envelope_bundle_with_an_invalid_signature_is_malformed` | — |
| `media plaintext` | covered | `client/dm_envelope::media_plaintext_round_trips_through_build_and_open`; `core/media::encryption_block_matches_and_negatives_reject`; `ts/media` — `opens the harness-produced single-chunk stream` | — |
| `canonical Unicode` | covered | `core/v2::harness_canonical_json_matches` (`harness/canonical`; кейсы `😀` в значении и `😀`/`￿` в ключах); `core/envelope::envelope_rejects_version_suite_unknown_and_non_canonical_text` | — |
| `self-copy count` | covered | `core/envelope::fscp_v2_self_copy_count_accepts_32_recipients_with_the_sending_device`; `..._accepts_31_recipients_without_the_sending_device`; `..._rejects_a_missing_self_copy`; кейсы `harness/envelope` | — |
| `old-epoch negative` | covered | `client/dm_envelope::build_rejects_an_old_epoch_self_copy`; `server/v2::active_sender_device_outside_the_envelope_epoch_is_recipients_incomplete`; кейсы `harness/envelope` | — |
| `session establishment` | covered | `client/delivery::peer_sessions_prefer_the_smallest_ready_session_id`; `client/delivery::consumed_opk_allows_only_same_session_re_reference`; `host/first_contact::a_first_contact_wire_answers_its_handshake_and_then_opens`; `host/establish::a_redelivered_first_message_is_refused_and_leaves_the_responder_record_untouched`; crossed-handshake E2E отсутствует (усиление, не GAP) | — |
| `new-account init` | covered | `server/lifecycle::new_account_init_needs_no_step_up`; `server/lifecycle::epoch_exact_replay_is_idempotent_and_different_body_conflicts`; `client/epoch_bootstrap::a_not_initialized_bootstrap_sends_only_the_first_epoch_fields` | — |
| `current recovery record` | partial | `server/lifecycle::recovery_backup_rotation_and_not_found`; `server/lifecycle::recovery_rotation_to_a_new_key_id_keeps_one_v2_record` (113a); pre-check — `server/lifecycle::recovery_pre_check_revision_below_watermark_rejects_before_any_store_write` и `..._primary_epoch_mismatch...` (116c); не покрыто: скрытие legacy v1 записи | PG-only |
| `approve v2` | covered | `client/d2d::approve_builds_and_verifies_both_halves`; `client/d2d::approve_rejects_a_single_valid_half`; `server/lifecycle::approve_v2_then_active_bundle_publishes`; `server/lifecycle::approve_v2_with_a_foreign_signature_is_rejected` | — |
| `D2D v2` | covered | `client/d2d::d2d_builds_and_opens_to_the_same_material`; server TTL — `server/lifecycle::server_expired_d2d_envelope_is_rejected_without_writing` (114b); client TTL — `client/d2d::d2d_client_expiry_rejects_at_and_after_the_boundary`, `client/d2d::d2d_client_expiry_opens_one_second_before_the_boundary`, `client/d2d::d2d_client_expiry_is_checked_before_the_envelope_is_parsed` (119a); negatives `d2d_open_rejects_a_signature_from_another_source`, `d2d_open_rejects_wrong_user_target_and_request_ids`, `d2d_open_rejects_a_version_1_envelope` | — |
| `fscp_v2_wire_validator_v1` | covered | артефакт `documents/test-vectors/fscp_v2_wire_validator_v1.json` (56 кейсов, только `{httpStatus, code}`), сгенерирован из `tools/fscp_harness/wire_validator.py`; consumer — `messaging/vector::fscp_v2_wire_validator_v1_artifact_cases_match_the_server_codes` (56/56) | — |
| `fscp_v2_prekey_lease_snapshot` | covered | `client/delivery::lease_bundle_and_opk_inclusion_verify`; `client/d2d::empty_opk_pool_snapshot_is_rejected_before_encapsulation` (114b); `client/delivery::lease_expiry_owner_and_inclusion_negatives` | — |
| `fscp_v2_bundle_revision_inflight` | covered | `server/v2::older_revision_inside_the_retained_window_is_accepted`; `server/v2::older_revision_outside_the_retained_window_is_malformed`; `server/v2::older_revision_with_different_security_fields_is_malformed`; `server/lifecycle::active_bundle_update_requires_stored_plus_one_and_retains_the_previous` | — |
| `fscp_v2_unlock_complete_backup_binding` | covered | `client/backup::unlock_payload_must_bind_the_outer_key_backup` (114a: swaps `backupKeyId`/`epochSetRevision`; v1 payload → `UnlockCompleteError::BackupBinding`); `client/backup::golden_negatives_fail_before_or_at_decrypt` | — |
| `fscp_v2_message_replay` | covered | `server/v2::accepted_send_persists_and_consumes_the_single_opk`; `server/v2::exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; `server/v2::same_message_uuid_with_a_different_wire_is_a_conflict` | — |
| `fscp_v2_message_replay_epoch` | covered | `server/v2::exact_replay_works_for_a_revoked_sender_device`; `server/v2::pending_sender_exact_replay_returns_the_stored_result_without_state_change` (119c); `server/v2::exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness`; `client/delivery::stored_exact_replay_bypasses_every_sender_credential_check` (revoked/pending/unknown, `epoch_current: false`, `bundle_revision_retained: false`) | — |
| `fscp_v2_unlock_complete` | covered | `core/backup::unlock_complete_payload_hashes_and_signatures_match_harness`; `client/backup::golden_unlock_payload_hashes_and_both_signature_halves` | — |
| `KDF input/AAD metadata` | covered | `core/backup::backup_aad_and_kdf_metadata_match_harness`; `client/backup::golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup`; `client/backup::golden_aad_lines_carry_kdf_and_aead_metadata` | — |
| `wordlist AAD` | covered | `core/backup::recovery_aad_and_wordlist_match_harness`; `client/backup::golden_negatives_fail_before_or_at_decrypt` (unknown `wordlist.id`, wrong `wordsCount` → `ManifestMismatch`) | — |
| `client verify order` | covered | `client/delivery::invalid_sender_signature_is_rejected_before_unwrap_and_consumes_no_opk` (обе половины, 0 unwrap/decap, OPK retention пуст, positive control); `client/delivery::bundle_identity_mismatch_is_rejected_before_unwrap` (`Malformed`, не `SignatureRejected`); `host/receive::host_receive_verifies_the_sender_signature_before_any_session_access`; `host/first_contact::host_first_contact_verifies_the_sender_signature_before_any_session_write` | — |
| `preview/preview server/client verify` | covered | `core/preview::aad_digest_preimage_and_signature_match_harness`; `notifications/preview::golden_envelope_is_accepted_and_stored_verbatim`; `notifications/http::malformed_preview_is_generic_push_not_an_http_error`; `notifications/http::preview_routes_require_a_wire_message_uuid`; client verify — общий `fscp_core`; web preview отсутствует по D28 | — |
| `organizer/organizer server/client verify` | env-gated | `core/organizer::golden_hybrid_signature_verifies`; `organizer/app::matching_registry_accepts_the_golden_wire`; `client/organizer::owner_and_epoch_mismatches_are_rejected_before_the_signature`; route-level — `organizer/routes_pg::cas_accepts_stored_plus_one_and_conflicts_otherwise` только при `FLORA_FCS2_PG=1` | PG-only |
| `cutover bootstrap` | covered | `server/lifecycle::bootstrap_from_active_requires_step_up`; `client/epoch_bootstrap::a_locked_bootstrap_sends_the_recovery_session_but_no_step_up`; `client/epoch_bootstrap::an_active_step_up_sends_the_token_verbatim` | — |
| `recovery watermark` | covered | `server/lifecycle::recovery_revision_below_watermark_is_rejected_without_a_write`; `server/lifecycle::recovery_primary_epoch_mismatch_is_rejected_without_a_write`; `server/lifecycle::recovery_rotation_to_a_new_key_id_keeps_one_v2_record` (113a); pre-check с нулём write-attempts — `server/lifecycle::recovery_pre_check_*` (116c) | — |
| `enrollment (pending/active)` | covered | `server/lifecycle::pending_enrollment_writes_and_caps_at_sixteen`; `server/lifecycle::pending_cap_rejects_the_seventeenth_device`; `client/delivery::active_bundle_activates_only_its_own_pending_device` | — |
| `pre-key lease/lease owner` | covered | `server/v2::lease_reserves_exactly_one_published_opk`; `server/v2::repeated_idempotency_key_returns_the_same_opk_without_burning_another`; `server/v2::foreign_lease_owner_is_malformed`; `client/delivery::lease_expiry_owner_and_inclusion_negatives` | — |
| `backup watermark/revision conflict` | covered | `client/backup::revision_pin_rejects_a_rollback_within_the_epoch`; `client/backup::fresh_install_admits_only_watermark_and_current_epoch`; `server/lifecycle::key_backup_manifest_hash_mismatch_and_below_watermark` | — |
| `lost-response exact-wire retry` | covered | `client/delivery::transport_retry_resends_the_persisted_wire_verbatim`; `web/v2_facade_tests::transport_failure_resends_the_byte_identical_persisted_wire` | — |
| `self-DM` | covered | `core/envelope::fscp_v2_self_dm_accepts_every_device_including_the_sender`; `core/envelope::fscp_v2_self_dm_rejects_a_set_without_the_sending_device`; кейсы `harness/envelope` | — |
| `fscp_v2_bundle_identity_rebind` | covered | `client/delivery::rebind_flow_rejects_the_envelope_and_resets_the_verified_safety_state` (classify → `Rebind`; `check_sender_device_bundle_v2` → `IdentityRebind`/`identity_rebind`; key-change + verified reset); `client/delivery::sender_bundle_identity_rebind_is_rejected`; `server/v2::account_identity_rebind_is_malformed` | — |
| `fscp_v2_lease_bundle_identity` | covered | `client/delivery::lease_bundle_and_opk_inclusion_verify` (`IdentityRebind`); `client/delivery::lease_expiry_owner_and_inclusion_negatives` (`DeviceKeyIdMismatch`, `UserMismatch`, `DeviceMismatch`); caller-path abort-before-Encaps/0 OPK — `client/delivery::foreign_lease_aborts_before_encapsulation_and_consumes_no_opk` (113b); переклассифицировано после сверки с §6 аудита (117a) | — |
| `fscp_v2_recipients_incomplete` | covered | `server/v2::unknown_or_inactive_recipient_device_is_recipients_incomplete`; `server/v2::missing_self_copy_is_recipients_incomplete`; `server/v2::active_sender_device_outside_the_envelope_epoch_is_recipients_incomplete`; `client/delivery::recipients_incomplete_rebuilds_under_a_new_message_uuid` | — |
| `fscp_v2_limits_basis` | covered | `client/backup::golden_limits_match_the_constants`; `client/backup::encoded_session_cap_is_96_kib`; `client/backup::sessions_per_epoch_cap_is_256`; `client/backup::epoch_and_plaintext_caps_are_4_and_8_mib`; `client/backup::outer_record_cap_is_12_mib` | — |
| `fscp_v2_skipped_cap` | covered | `client/backup::skipped_cap_boundary_is_512`; `client/v2::ratchet_limits_leave_state_untouched` (512-jump принят, 513-й отвергнут) | — |
| `fscp_v2_d2d_envelope_limit` | covered | `core/d2d::envelope_limits_match_harness`; `client/d2d::d2d_single_epoch_over_2_mib_is_recovery_phrase_only`; `client/d2d::d2d_total_staged_over_8_mib_is_recovery_phrase_only`; `client/d2d::d2d_open_rejects_an_oversize_envelope_with_413`; `server/lifecycle::d2d_envelope_above_the_four_mib_cap_is_too_large` | — |
| `fscp_v2_backup_budget_prune` | covered | `client/backup::over_budget_prunes_own_skipped_before_anything_else`; `client/backup::auto_prune_only_fully_unused_own_sessions_oldest_first`; `client/backup::nothing_left_to_prune_is_a_typed_too_large_with_no_rewrite` | — |
| `fscp_v2_prekey_lease_request` | covered | `client/delivery::lease_request_json_uses_the_exact_field_names`; `server/v2::lease_request_invalid_for_unknown_mismatched_or_inactive_devices`; `server/v2::nil_fields_in_the_lease_request_are_rejected_without_reservation` | — |
| `fscp_v2_d2d_subset_transfer` | partial | `client/d2d::d2d_open_rejects_a_multi_subset_envelope_in_g1_g2`; `server/lifecycle::d2d_subset_count_above_one_is_envelope_invalid`; сам transfer/completion/partial-failure/TTL — post-G2 (D64/D67), вне G1 | harness/vector |
| `safety-number user/epoch binding` | covered | `client/dm_envelope::harness_safety_number_matches`; `web/facade::safety_number_v2_is_independent_of_participant_order_and_epochs`; `bridge/lib::the_safety_number_surface_binds_both_identity_pairs` | — |
| `backup revision rollback/fresh-install watermark` | covered | `client/backup::revision_pin_rejects_a_rollback_within_the_epoch`; `client/backup::fresh_install_admits_only_watermark_and_current_epoch`; `client/backup::cas_accepts_only_stored_plus_one` | — |
| `recipients overflow` | covered | `server/v2::more_than_32_recipients_is_recipients_limit_exceeded`; `server/v2::more_than_16_active_sender_devices_is_recipients_limit_exceeded`; кейс `harness/envelope` | — |
| `non-canonical date/padding negatives` | covered | `client/dm_envelope::open_rejects_plaintext_rules_and_oversized_padding`; `core/envelope::harness_padding_round_trip_and_negatives`; `core/envelope::envelope_rejects_version_suite_unknown_and_non_canonical_text`; `server/v2::created_at_freshness_is_five_minutes` | — |

### 2.2. Дополнительные идентификаторы `FCS2-G1` (37 строк)

| Идентификатор | Статус | Покрывающий тест (файл::функция) или точная причина | Residual class |
| --- | --- | --- | --- |
| `fscp_v2_pqxdh_transcript` | covered | `client/v2::pqxdh_with_one_time_pre_key_matches_harness`; `client/v2::pqxdh_without_one_time_pre_key_matches_harness`; `harness/pqxdh` | — |
| `fscp_v2_message_transcript` | covered | `client/dm_envelope::harness_envelope_builds_byte_exact`; `client/dm_envelope::envelope_open_rejects_aad_and_padding_tampering`; `harness/envelope` | — |
| `fscp_v2_ratchet` | covered | `client/v2::pqxdh_session_ratchet_round_trip`; `client/v2::out_of_order_and_duplicate_do_not_corrupt_state`; `client/v2::superseded_ratchet_key_replay_is_duplicate_without_state_change`; `harness/ratchet` | — |
| `fscp_v2_initiator_ready` | covered | `host/first_contact::a_first_contact_wire_answers_its_handshake_and_then_opens`; native/web-тест с тем же смыслом `the_first_inbound_dm_answers_the_handshake_without_a_prior_session` (имя не содержит `initiator_ready`) | — |
| `fscp_v2_backup`, `fscp_v2_recovery` | covered | `client/backup::golden_backup_opens_and_reseals_to_the_same_bytes`; `client/backup::golden_recovery_opens_and_reseals`; `core/backup::backup_aad_and_kdf_metadata_match_harness`; `harness/backup` | — |
| `fscp_v2_safety_number` | covered | `web/facade::safety_number_v2_matches_the_harness_golden`; `client/dm_envelope::harness_safety_number_matches`; `harness/safety` | — |
| `fscp_v2_device_approve` | covered | `client/d2d::approve_builds_and_verifies_both_halves`; `client/d2d::approve_rejects_a_single_valid_half`; `server/lifecycle::approve_v2_then_active_bundle_publishes` | — |
| `fscp_v2_device_enrollment` | covered | `server/lifecycle::pending_enrollment_writes_and_caps_at_sixteen`; `server/lifecycle::stale_pending_devices_are_reaped_and_free_a_slot`; `server/lifecycle::active_bundle_requires_pending_and_approve` | — |
| `fscp_v2_bootstrap` | covered | `server/lifecycle::bootstrap_from_active_requires_step_up`; `client/epoch_bootstrap::a_locked_bootstrap_sends_the_recovery_session_but_no_step_up` | — |
| `fscp_v2_prekey_lease` | covered | `server/v2::lease_reserves_exactly_one_published_opk`; `client/delivery::lease_bundle_and_opk_inclusion_verify` | — |
| `fscp_v2_backup_manifest` | covered | `server/lifecycle::key_backup_cas_and_manifest_roundtrip`; `server/lifecycle::key_backup_manifest_hash_mismatch_and_below_watermark`; `client/backup::golden_plaintext_is_canonical_and_commits_the_epoch_set` | — |
| `fscp_v2_backup_watermark` | covered | `client/backup::fresh_install_admits_only_watermark_and_current_epoch`; `server/lifecycle::key_backup_manifest_hash_mismatch_and_below_watermark` | — |
| `fscp_v2_recovery_records` | partial | `server/lifecycle::recovery_backup_rotation_and_not_found`; `server/lifecycle::recovery_rotation_to_a_new_key_id_keeps_one_v2_record` (113a); не покрыто: скрытие legacy v1 записи | PG-only |
| `fscp_v2_epoch_binding` | covered | `client/dm_envelope::envelope_ratchet_round_trip_with_distinct_epochs`; `client/v2::d36_context_and_header_carry_the_expected_fields` | — |
| `fscp_v2_session_epoch_state` | covered | `client/backup::golden_ratchet_state_and_session_epochs_roundtrip`; `client/d2d::d2d_builds_and_opens_to_the_same_material` | — |
| `fscp_v2_replay_duplicate_no_compromise` | covered | `client/delivery::fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays`; `host/receive::fscp_v2_replay_duplicate_no_compromise_host_store_three_exact_replays_change_nothing` (119b); `client/delivery::stored_exact_replay_bypasses_every_sender_credential_check` | — |
| `fscp_v2_preview_key_absent` | covered | `web/facade::a_web_device_bundle_publishes_a_null_preview_key`; `notifications/preview::preview_key_null_rotation_and_unknown_are_generic_push` | — |
| `fscp_v2_first_recovery` | covered | `server/lifecycle::unlock_complete_first_recovery_creates_the_identity_row`; `server/lifecycle::unlock_complete_repeat_is_idempotent_and_conflicting_identity_is_rejected` | — |
| `fscp_v2_self_dm` | covered | `core/envelope::fscp_v2_self_dm_accepts_every_device_including_the_sender`; `core/envelope::fscp_v2_self_dm_rejects_a_set_without_the_sending_device`; `harness/envelope` | — |
| `fscp_v2_unlock_complete_v2_domain` | covered | `core/backup::unlock_complete_payload_hashes_and_signatures_match_harness` (точный payload `flora.messaging.unlock-complete.v2`); `client/backup::golden_unlock_payload_hashes_and_both_signature_halves`; v1 payload на v2-пути отвергается `UnlockCompleteError::BackupBinding` — `client/backup::unlock_payload_must_bind_the_outer_key_backup` (114a); переклассифицировано после сверки с §6 (117a) | — |
| `fscp_v2_d2d_recovery` | covered | `client/d2d::d2d_builds_and_opens_to_the_same_material`; `client/d2d::d2d_open_rejects_a_version_1_envelope`; `client/d2d::d2d_open_rejects_wrong_user_target_and_request_ids`; `client/d2d::d2d_open_rejects_a_signature_from_another_source`; server `server/lifecycle::server_expired_d2d_envelope_is_rejected_without_writing`; client TTL — `client/d2d::d2d_client_expiry_rejects_at_and_after_the_boundary` (119a) | — |
| `fscp_v2_media` | covered | `core/media::constants_and_sizes_match_harness`; `messaging/http::media_v2_upload_rejects_bad_chunk_size_before_storage`; `messaging/http::media_v2_upload_rejects_stream_length_mismatch_and_over_cap`; `ts/media` — `matches the golden stream-length table` | — |
| `fscp_v2_organizer`, `fscp_v2_organizer_server`, `fscp_v2_organizer_client_verify` | env-gated | `core/organizer::golden_hybrid_signature_verifies`; `organizer/app::matching_registry_accepts_the_golden_wire`; `client/organizer::owner_and_epoch_mismatches_are_rejected_before_the_signature`; route — `organizer/routes_pg::cas_accepts_stored_plus_one_and_conflicts_otherwise` только при `FLORA_FCS2_PG=1` | PG-only |
| `fscp_v2_preview`, `fscp_v2_preview_server`, `fscp_v2_preview_client_verify` | covered | `core/preview::aad_digest_preimage_and_signature_match_harness`; `notifications/preview::golden_envelope_is_accepted_and_stored_verbatim`; `core/preview::preview_negatives_reject`; client verify — общий `fscp_core` | — |
| `fscp_v2_recovery_plaintext` | covered | `client/backup::golden_recovery_opens_and_reseals`; `core/backup::recovery_aad_and_wordlist_match_harness` | — |
| `fscp_v2_signed_prekey_lifetime` | covered | `client/delivery::signed_pre_key_is_retained_for_the_whole_epoch` | — |
| `fscp_v2_backup_passphrase` | covered | `client/backup::golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup` | — |
| `fscp_v2_normal_epoch_rotation` | covered | `server/lifecycle::golden_normal_rotation_locks_the_old_epoch_and_starts_the_new_one_at_revision_one`; `client/epoch_rotation::golden_request_is_reproduced_exactly` | — |
| `fscp_v2_bundle_revision` | covered | `server/lifecycle::active_bundle_update_requires_stored_plus_one_and_retains_the_previous`; `client/backup::revision_pin_rejects_a_rollback_within_the_epoch` | — |
| `fscp_v2_prekey_lease_expiry` | covered | `server/v2::expired_reserved_lease_is_discarded_and_the_next_lease_uses_another_opk`; `client/delivery::lease_expiry_owner_and_inclusion_negatives` | — |
| `fscp_v2_backup_merge` | covered | `client/backup::multi_device_merge_copies_foreign_sessions_and_updates_own`; `client/backup::merge_union_bumps_the_epoch_set_revision`; `client/backup::merge_duplicate_epoch_material_must_be_byte_equal` | — |
| `fscp_v2_backup_limits` | covered | `client/backup::golden_limits_match_the_constants`; `core/backup::backup_plaintext_is_strict_canonical_and_within_limits` | — |
| `fscp_v2_put_key_backup_identity` | covered | `server/lifecycle::key_backup_identity_conflict_and_epoch_mismatch`; `server/lifecycle::key_backup_rejects_version_kdf_and_foreign_user` | — |
| `fscp_v2_post_epochs_signature` | covered | `server/lifecycle::epoch_bundle_must_bind_to_the_requested_identity_and_revision`; `server/lifecycle::golden_normal_rotation_request_carries_no_v1_identity_fields` | — |
| `fscp_v2_unlock_payload_encoding` | covered | `core/backup::unlock_complete_payload_hashes_and_signatures_match_harness`; `client/backup::unlock_payload_must_bind_the_outer_key_backup` | — |
| `fscp_v2_optional_field_presence` | covered | `client/epoch_bootstrap::both_optional_fields_are_sent_together_from_the_plan`; `client/epoch_bootstrap::a_locked_bootstrap_sends_the_recovery_session_but_no_step_up` | — |
| `fscp_v2_preview_pad` | covered | `core/preview::pad_buckets_match_harness` | — |

Итог ledger: `covered` — 85, `partial` — 3, `env-gated` — 2, `open` — 0; всего 90 строк. Partial: `current recovery record` и `fscp_v2_recovery_records` (только legacy v1 hidden, PG-фикстура) и `fscp_v2_d2d_subset_transfer` (post-G2, D64/D67); env-gated: organizer route evidence.

## 3. Slice history

Волны 113–119. 113–118 — tests/docs-only; 119a — production seam (D2D client expiry), 119b–119c — tests-only, 119d — read-only бриф. Гейты — заголовки журнала; полный текст приёмки — в соответствующих волнах.

| Слайс | Волна | Зона (tests only) | Что добавлено | Гейт (журнал) |
| --- | --- | --- | --- | --- |
| `FCS2-6-A` | 113a | `server/lifecycle` | recovery server negatives: watermark, primary-epoch mismatch, ротация на новый `recoveryKeyId` с `revision + 1` | `flora-messaging` default 107/0; `--features fcs2` 268/0 (+3); clippy оба профиля 0; fmt; doc-lint 154/0 |
| `FCS2-6-B` | 113b | `client/delivery` | verify order до unwrap, identity mismatch → `Malformed`, foreign lease abort до Encaps, 0 OPK | `fscp-client` fcs2 529/0 (+3); default 361/0; clippy оба профиля 0; fmt |
| `FCS2-6-C` | 114a | `client/delivery`, `client/backup` | rebind → reject + key-change + verified reset; unlock binding swaps `backupKeyId`/`epochSetRevision`; v1 payload | `fscp-client` fcs2 532/0 (+3); default 361/0; clippy оба профиля 0; fmt |
| `FCS2-6-D` | 114b | `client/d2d`, `server/lifecycle`, `server/v2` | empty-OPK-pool snapshot до Encaps; server expired D2D → `NotFound`/404 без записи; test-clock `d2d_now` | `fscp-client` fcs2 533/0; `flora-messaging` fcs2 269/0; clippy оба крейта во всех профилях 0; fmt |
| `FCS2-6-E` | 115a | `client/manifest` (+ одна регистрация в `v2/mod.rs`) | исполняемый манифест: 93 идентификатора §2/§2.1 → файл + реальная функция + golden (12 привязок) | `fcs2_vector_manifest` 2/0; `fscp-client` fcs2 534→536; default 361/0; clippy 0; fmt; doc-lint 154/0; purity 3 crates/133 files/0 |
| `FCS2-6-F` | 115b | `core/envelope` | пять именованных recipient-policy тестов по кейсам `harness/envelope` | `fscp-core` fcs2 94→99/0 (+5); default 48/0; clippy оба профиля 0; fmt; doc-lint 154/0 |
| — (3× replay) | 115c | `client/delivery` | литеральные 3× `ExactStoredReplay`, emit flags false, byte-identical ключи/результат, positive control | `fscp-client` fcs2 534/0 (+1); default 361/0; clippy оба профиля 0; fmt |
| — (receive e2e) | 116a | `host/receive` | `receive_dm_v2`: verify обеих подписных половин до любого доступа к сессии; 0 reads/writes | `flora-client-fscp` fcs2 284→285/0; clippy оба профиля 0; fmt |
| — (first-contact e2e) | 116b | `host/first_contact` | `answer_inbound_handshake_v2`: verify до PQXDH/session write; positive control — ровно одна запись | `flora-client-fscp` fcs2 285/0; clippy оба профиля 0; fmt |
| — (recovery pre-check) | 116c | `server/lifecycle` | recording-store дубль: reject до store-write, 0 write-attempts; positive control — ровно одна запись | `flora-messaging` fcs2 269→272/0 (+3); default 107/0; clippy оба профиля 0; fmt |
| `FCS2-6-G` | 119a | `client/d2d`, `client/error`, `host/v2_d2d` | client TTL: expectation несёт expiry/now; `Expired` до парсинга/подписи/unwrap; host парсит `expires_at` (RFC 3339) и передаёт now; malformed — typed | `fscp-client` fcs2 536→539/0; default 361/0; `flora-client-fscp` fcs2 289/0; clippy оба крейта во всех профилях 0; fmt |
| — (host 3× replay) | 119b | `host/receive` | три литеральных exact replay на одном persisted store: stored result, session/replay/outbox byte-identical, positive control | `flora-client-fscp` fcs2 289/0; default 160/0; clippy оба профиля 0; fmt |
| — (pending sender replay) | 119c | `server/v2` | `pending` sender exact replay до registry/freshness/OPK; conflict 409; fresh pending → malformed; state equal | `flora-messaging` fcs2 273→274/0; default 107/0; clippy оба профиля 0; fmt |

Приёмка оркестратора перезапускала гейты после каждой волны: 113 — `fscp-client` 529/361, `flora-messaging` 268/107, clippy четыре профиля 0, fmt, doc-lint 154/0, paths 3524/0; 114 — 533/361, 269/107, clippy четыре профиля 0, fmt, doc-lint 154/0, paths 3524/0; 115 — `fscp-client` 536/361, `fscp-core` 99/48, clippy четыре профиля 0, fmt, doc-lint 154/0, paths 3525/0; 116 — `flora-client-fscp` 285, `flora-messaging` 272/107, `fscp-client` 536, `fscp-core` 99/48, clippy шесть профилей 0, fmt, doc-lint 154/0, paths 3525/0; 119 — `fscp-client` 539/361, `flora-client-fscp` 289 (default 160), `flora-messaging` 274/107, clippy шесть профилей 0, fmt, doc-lint 156/0, paths 3532/0.

Тестовые диффы аддитивные: 113 `+511/−5` (только import-reflow), 114 `+921/−14` (import/clock reflow), 115 `+207` tracked `+845` new, 116 `+787/−11` (импорты и регистрация), 119 (включая production TTL seam; минусы — обновление `expectation()` и reflow импортов). Векторы, голдены и манифесты не менялись; 119a — единственная продовая правка.

## 4. Freeze / non-claim

- **Консолидированные v2-векторы не заморожены.** `documents/test-vectors/**` не изменялся: `git status --porcelain documents/test-vectors` на этом дереве пуст. `tools/fscp_harness/goldens/**` не изменялся (status пуст); новые голдены не создавались, манифест 115a только читает существующие файлы. **Дельта 2026-12-12 (wave 147):** добавлен тест-пин целостности 14 harness-goldens (`fcs2_golden_digests_match_the_integrity_pin`, см. §5); это детекция дрейфа, а не freeze консолидированного набора — набор по-прежнему не заморожен.
- **`documents/test-vectors/**` не тронут**; v1-артефакт `fscp-wire-validator-v1.json` остаётся v1 и не выдаётся за v2.
- **Ни один тест не удалён, не подогнан и не ослаблен.** Диффы волн аддитивные (см. §3); минусовые строки — import/clock reflow по тексту приёмки. 115b переиспользует существующие helper-функции, исходные тесты не удалялись; 116c не меняет существующий fake store. Манифест 115a ловит удаление/переименование привязанных тестов и файлов.
- **CI не объявляется зелёным сверх перечисленных гейтов.** Исполнялись только per-crate тесты/clippy, fmt, doc-lint, paths (и purity в 115a). Workspace-wide `cargo test`/`clippy`, `cargo deny`, архитектурный валидатор, `npm run ci`, wasm/FFI-сборки и бюджеты в волнах 113–116 не запускались; см. §6.
- **Аудит и план не переписаны.** `fcs2_6_vectors_audit.md` и `implementation_plan.md` в этой задаче не редактировались; статусы §2–§3 аудита — снимок волны 112, дельта — его §6.
- **`FCS2-G1`/`FCS2-G2` не закрыты.** Evidence-запись не заменяет G1 и не является внешним аудитом `FCS2-7b`; активация не включена (D15).
- **`covered` не означает полноту негативов §17.** Golden-кейс, исполняемый тестом с общим именем, и недобор негативов остаются `partial`/residual.

## 5. Residuals with owner class

### PG-only

- **Legacy v1 hidden в recovery records.** Строки `current recovery record` и `fscp_v2_recovery_records`: ротация, один v2-record и pre-check покрыты (113a/116c), но сокрытие legacy v1 записи требует PG-фикстуры и флага `FLORA_FCS2_PG=1`; волны 113–116 PostgreSQL не запускали.
- **Organizer route evidence.** Строки `organizer/organizer server/client verify` и `fscp_v2_organizer*`: application-level тесты безусловны, route-тест `organizer/routes_pg` исполняется только при `FLORA_FCS2_PG=1`. Локальный прогон 2026-12-09 (`flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg`) зафиксирован в [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md) §7 как 2/2 pass; это не гейт волн 113–116 и не безусловное CI-доказательство.
- **PG-контекст (не ledger).** Там же §7: `flora-messaging --features fcs2 --test fscp_v2_pg` — 6/8, два pre-existing red (Windows `OffsetDateTime` 100-ns точность; `normal_rotation_cas_miss` ожидает 0 idempotency-записей при genesis-записи). Эти наборы вне гейтов волн 113–116.

### Spec decision

- **D2D client TTL — закрыт (119a).** `D2dTargetExpectationV2` несёт `expires_at_unix_seconds` и `now_unix_seconds`; `open_d2d_recovery_v2` отвергает `now >= expires` типизированным `D2dRecoveryError::Expired` (`envelope_rejected`, client-local) до парсинга/подписи/unwrap. Host `apply_d2d_recovery_v2` принимает `now_unix_seconds` и парсит `stored.expires_at` через `time` (RFC 3339); malformed — `Malformed("expiresAt")`. `now = expires - 1` открывается, `now = expires`/`+1` отклоняются без записи vault. Серверный TTL не менялся.

### Harness / vector

- **`fscp_v2_wire_validator_v1` — закрыт (wave 118).** Артефакт `documents/test-vectors/fscp_v2_wire_validator_v1.json` (56 кейсов, `{httpStatus, code}`) сгенерирован harness-модулем `tools/fscp_harness/wire_validator.py` (self-test 637 checks, byte-identical rerun) и потребляется `vector_tests.rs` (56/56). **Отклонение от §5.5 плана:** файл 3.85 MB вместо оценки 300–700 KiB из-за полного wire в каждом кейсе; baseline+patch fallback не применён, так как он требовал нового `vectorId`, а имя `fscp_v2_wire_validator_v1` закреплено заданием. **Решение 2026-12-10 (D71):** размер принят as-is — byte-exact wires и есть суть validator-golden, два oversize-кейса дают 1 187 514 B, остальные ciphertext уникальны, сжатие схемы дало бы мало; заморозка разрешена под текущим `vectorId`; SHA-256 `580fc245…`.
- **Переклассифицированы после 117a.** `fscp_v2_unlock_complete_v2_domain` и `fscp_v2_lease_bundle_identity` переведены в `covered`: 114a даёт v1-payload negative точным `BackupBinding`, 113b — caller-path abort до Encaps с нулём OPK; §6 аудита дополнен теми же строками.
- **Crossed-handshake E2E.** Аудит §3 (`FCS2-2`) фиксирует отсутствие отдельного crossed-handshake E2E; simultaneous проверен на уровне registry двух направленных сессий. Это кандидат на усиление, не GAP.
- **3× replay на host-store — закрыт (119b).** `host/receive::fscp_v2_replay_duplicate_no_compromise_host_store_three_exact_replays_change_nothing`: три литеральных replay на одном persisted store, каждый возвращает сохранённый результат, session/replay/outbox byte-identical после каждой итерации, новых записей нет; positive control открывает свежий wire.
- **D2D subset transfer.** Отказ multi-subset в G1/G2 покрыт; сам transfer/completion/partial-failure/TTL — post-G2 (D64/D67), вне G1.
- **Production call-site rebind-проверки.** Волна 113 (находка 4): `check_sender_device_bundle_v2` (D54 identity rebind) имеет в Rust только реэкспорт и тесты, продакшен-вызовов нет; вопрос уровня host/gateway, прод не менялся. **Решение 2026-12-10:** вызов отложен до волны v2 read-wiring (`FCS2-5a`), где появится production-путь `open_dm_envelope_v2`; в DoD той волны — `check_sender_device_bundle_v2` на receive, reject при rebind, key-change warning и reset verified/safety-number. Сейчас вызов был бы мёртвым кодом: production web читает v1 (`openDmEnvelope`/`openDmEnvelopeUnpinned`), у `open_dm_envelope_v2` нет host-binding.

### Freeze record: `fscp_v2_wire_validator_v1` (D71, 2026-12-10)

- **Канон:** `vectorId` остаётся `fscp_v2_wire_validator_v1`; golden заморожен as-is: **3 847 014 B**, SHA-256 `580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25` (решение D71, [`fcs2_decision_record.md`](fcs2_decision_record.md)). Freeze покрывает только server-validator golden; консолидированный набор v2-векторов не заморожен.
- **Проверка** из корня репозитория, по Git blob, а не по checkout-форме:

```sh
git cat-file -s HEAD:documents/test-vectors/fscp_v2_wire_validator_v1.json
git cat-file blob HEAD:documents/test-vectors/fscp_v2_wire_validator_v1.json | sha256sum
```

Ожидание: `3847014` и `580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25`.

- **CRLF-оговорка:** Windows-checkout с `core.autocrlf` может дать `w/crlf` в `git ls-files --eol`; тогда `sha256sum` файла на диске даёт `63284c50…`, 3 848 860 B. Это форма checkout, а не дрейф артефакта: канонические метрики считаются по blob; для проверки на диске нужно нормализовать в LF (`git cat-file`) или перегенерировать артефакт wrapper'ом. Baseline волны 139 зафиксировал `w/crlf` и `63284c50…` / 3 848 860 B; на момент этой проверки (2026-12-11) рабочая копия была LF и совпадала с blob (`sha256sum` = `580fc245…`, 3 847 014 B). Дисковая форма зависит от checkout/перегенерации; канон: blob.
- **Provenance и consumer:** артефакт генерируется `tools/fscp_harness/wire_validator.py` через `documents/test-vectors/_gen_fscp_v2_wire_validator_v1.py` (единственный writer), повторный прогон byte-identical; consumer `products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/vector_tests.rs::fscp_v2_wire_validator_v1_artifact_cases_match_the_server_codes` исполняет 56/56 кейсов (wave 118). D71 требует independent review (FCS2-G1 panel); freeze не закрывает `FCS2-6`.

### Freeze record: harness goldens integrity pin (wave 147, 2026-12-12)

Механическая фиксация целостности всех 14 tracked goldens `tools/fscp_harness/goldens/**`. Это **не** freeze консолидированного набора и **не** новый `vectorId`: новых байтов, файлов и решений (`D`) не создано; нормативные вопросы консолидированного freeze (считать ли digest-над-goldens набором, входят ли harness-goldens в §17-реестр, допустим ли freeze до `FCS2-5a/5b`, нужен ли independent review) остаются за спекой/пользователем.

- **Consumer:** `products/fscp/crates/fscp_client/src/v2/vector_manifest_tests.rs::fcs2_golden_digests_match_the_integrity_pin` — читает каждый файл, нормализует `\r\n → \n` и сверяет per-file SHA-256, затем агрегат по отсортированным строкам `path\0sha256\n`. Существующие 93 записи манифеста не переклассифицированы.
- **CRLF-оговорка:** канон — Git blob (LF); Windows-checkout даёт CRLF, поэтому тест нормализует переводы строк. Все 14 LF-нормализованных файлов совпали с `git cat-file blob HEAD:<path>`.

| Golden | SHA-256 (LF) |
| --- | --- |
| `backup_v2.json` | `ea3a4bcd93d53da6d3f10e4cfb1e1a421e5e012fa9129ef14eed2ee8a0924163` |
| `canonical_v2.json` | `1accb2f7de85193bad39e2c6323483156def38f4dc4d21921f76af52f181cc32` |
| `d2d_v2.json` | `a2a7bd88dcbd0be8707b00f39b72762d48741864da403b34299ab42e9dc66d54` |
| `device_bundle_v2.json` | `2d3a676df3297280eae70ad2433193c1dcaee9bc03bff851c6a906ffeb1b441f` |
| `envelope_v2.json` | `1558ab83f55bb9c66a262c411238a827772bad7e205cc81a339a35dcc30f02c7` |
| `ids_v2.json` | `f4e55336af5f4ac427f3fd11a54518458384d918dfe4007c6e29aef86bc18c73` |
| `media_v2.json` | `c45c4d561c2b4ad78503ed2d9ae4dd19185bc9bea670042a42e18a82ff88b959` |
| `normal_epoch_rotation_v2.json` | `d0f3612ea008406880bfa79e3a0ed7fc360d77d25fd163177ad7c012fafae542` |
| `organizer_v2.json` | `7f3431727111ee9fe5e4db09a519cf06fc29e31ba2b07fcac232f703f6302bda` |
| `pqxdh_v2.json` | `b82bf021d63c0f42457261285fe22441892f975752b72d8780dd6921b262af12` |
| `preview_v2.json` | `769ffe2021a8269b3f472877c306548687d8fb7c93da020bc002529e474344ec` |
| `ratchet_v2.json` | `3451224c7dc40963636b4ef2a519a50a3a7fe611843587cbe4ae5a9ab1245672` |
| `safety_number_v2.json` | `533385f26e5a8c01204246cec1da8a224e5b94869368a1cf1392e37a34f0d9a4` |
| `wire_validator_v2.json` | `580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25` |

**Агрегат:** `ae88c7d7d91b49a8e61ec2e564e2278bad5a4b8c9f6cbcafe75716603643f978`.

- **Post-G2 не входит:** `fscp_v2_d2d_subset_transfer`, groups, franking receipt/server keys остаются вне G1 и вне этого пина; `organizer_v2.json` запинен как существующий файл, но route-level PG-доказательство остаётся env-gated.
- **Freeze консолидированного набора остаётся открытым:** `FCS2-6` не закрыт, `documents/test-vectors/**` не изменялся, новые `fscp_v2_*` имена не вводились.

### Environment (G1 workspace/FFI/wasm/budgets)

- **Workspace/CI-гейты волн 113–116 не запускались; wave 117 их прогнал.** Результаты — §6 и read-only отчёт 117c; `cargo deny` был красным и исправлен bump до `serde_json` 1.0.157. FFI/wasm/бюджеты не входят в эти гейты.
- **FFI/wasm/бюджеты не перемерялись.** FFI cross-build, wasm-сборки и бюджеты — предмет `FCS2-G1`; [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md) фиксирует host-side гейты на дереве 2026-12-06 и блокировки: iOS FFI (macOS/Xcode), PostgreSQL, browser E2E, device. Эти числа относятся к другому дереву/дате и здесь не переиспользуются как доказательство.
- **`FCS2-G1` остаётся открытым**; путь к G1 — readiness §5, консолидированные векторы `FCS2-6` стоят после `5b-mobile`/`P7-4b`.

## 6. Gates

Таблица ниже: исторический срез волн 113–118 (2026-12-09); актуальные числа на 2026-12-11: в §6.1. «Оркестратор»: перезапуск при приёмке волны; «субагент»: гейт слайса.

| Гейт | Команда | Результат (финальное дерево волны 116) | Кто запускал |
| --- | --- | --- | --- |
| fmt | `cargo fmt --all --check` | pass (`fmt` в каждой волне) | оркестратор, 113–116 |
| tests, `fscp-client` default | `cargo test -p fscp-client` | 361/0 | оркестратор, 113–116 |
| tests, `fscp-client` fcs2 | `cargo test -p fscp-client --features fcs2` | 536/0 (529 в 113b, 532 в 114a, 533 в 114b, 534 в 115c) | оркестратор; слайсовые гейты — субагенты |
| tests, `fscp-core` default | `cargo test -p fscp-core` | 48/0 | оркестратор, 115–116 |
| tests, `fscp-core` fcs2 | `cargo test -p fscp-core --features fcs2` | 99/0 (94 до 115b) | оркестратор, 115–116 |
| tests, host | `cargo test -p flora-client-fscp --features fcs2` | 285/0 (284 до 116a) | оркестратор, 116 |
| tests, `flora-messaging` default | `cargo test -p flora-messaging` | 107/0 | оркестратор, 113–116 |
| tests, `flora-messaging` fcs2 | `cargo test -p flora-messaging --features fcs2` | 273/0 (268 в 113a, 269 в 114b, 272 в 116c, +1 в 118b) | оркестратор; слайсовые гейты — субагенты |
| manifest | `cargo test -p fscp-client --features fcs2 fcs2_vector_manifest` | 2/0 | субагент 115a; в составе 536/0 — оркестратор 115–116 |
| clippy | `cargo clippy -p fscp-client -p fscp-core -p flora-messaging --all-targets -- -D warnings` и то же с `--features fcs2`; `cargo clippy -p flora-client-fscp --features fcs2 --all-targets -- -D warnings` | 0 по обоим профилям каждого крейта (в 116 — «шесть профилей 0»); host — 0 | оркестратор, 113–116; слайсовые — субагенты |
| doc-lint | `node tools/doc_lint.mjs` | 156/0 (154 до 117) | оркестратор, 113–118 |
| paths | `node tools/check_path_names.mjs` | 3532/0 (3525 до 117) | оркестратор, 113–118 |
| purity | `node tools/check_fscp_purity.mjs` | 3 crates / 133 files / 0 (117, 118) | субагент 115a/118a; оркестратор 118 |
| harness self-test | `python tools/fscp_harness/self_test.py` | 637 checks (wave 118); 292 до 118a | субагент 118a; оркестратор 118 |
| artifact reproducibility | `generate_goldens.py` + `_gen_fscp_v2_wire_validator_v1.py` twice | byte-identical SHA-256 (wave 118) | оркестратор 118 |
| workspace tests | `cargo test --workspace` | 3185/0/7 ignored (wave 117) | субагент 117c + оркестратор после `serde_json` bump |
| workspace clippy | `cargo clippy --workspace --all-targets -- -D warnings` | 0 diagnostics (wave 117) | субагент 117c + оркестратор |
| deny | `cargo deny check` | после bump `serde_json` 1.0.150→1.0.157: advisories/bans/licenses/sources ok (wave 117) | оркестратор |
| architecture | `pwsh ./tools/validate_architecture_rust.ps1` | pass, 79 crates (wave 117) | субагент 117c |
| JS/TS CI | `npm run typecheck` / `npm run lint` / `npm test` | 5 workspaces; 2574/0/5 skipped; lint 0 errors/30 warnings; `apps/web` 454/0, `apps/gov` 70/0, `products/fgce` 12/0/2 skipped — отдельно, вне root workspaces | субагент 117c |
| wasm/FFI/бюджеты | сборки и измерения `FCS2-G1` | не запускались | — |

Гейты этой записи (после создания файла): `node tools/doc_lint.mjs` — `doc-lint: 155 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations`; `node tools/check_path_names.mjs` — `path-names: ok (3526 paths; baseline 0)`. До создания документа журнал фиксировал 154/0 и 3525/0.

### 6.1. Gates delta 2026-12-11 (waves 117–139)

Источник: baseline волны 139 ([`implementation_plan.md`](implementation_plan.md), Wave 139) и приёмка волны 138. Прогоны локальные; GitHub Actions не запускался.

| Гейт | Команда | Результат (2026-12-11) |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | pass |
| clippy, workspace default | `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| clippy, workspace fcs2 | `cargo clippy --workspace --all-targets --features fcs2 -- -D warnings` | 0 |
| tests, workspace default | `cargo test --workspace` | **3201 passed / 0 failed / 7 ignored** (284 тестовых бинаря; захвачено волной 139b) |
| tests, workspace fcs2 | `cargo test --workspace --features fcs2` | **4020 passed / 0 failed / 7 ignored** (284 бинаря; захвачено волной 139b) |
| deny | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` (после patch-bumps `ecdsa 0.17.1`, `lettre 0.11.26`, `email-encoding 0.4.4`) |
| architecture | `pwsh ./tools/validate_architecture_rust.ps1` | pass, 79 crates |
| purity | `node tools/check_fscp_purity.mjs` | 3 crates / 133 files / 0 |
| feature map | `node tools/check_client_web_features.mjs` | exact 5 features; 4 host + 4 wasm профиля |
| chat-fscp | `npm run check:chat-fscp` | 71 chat + 274 non-chat / 0 violations |
| doc-lint | `node tools/doc_lint.mjs` | 157/0 |
| paths | `node tools/check_path_names.mjs` | 3554/0 |
| ts-allowlist | `node tools/ts_allowlist.mjs --job ts-allowlist` и остальные 4 job (`js-allowlist`, `native-bridge-allowlist`, `ts-import-boundary`, `loc-ratchet`) | 5/5 ok; 479 hand-written / 4 generated / 483 on disk; 73 accepted boundary; loc 479/479 |
| apps/web | `npm --prefix apps/web run typecheck`; `npm --prefix apps/web test`; `npm --prefix apps/web run lint` | typecheck pass; 497/0; lint 0 errors / 154 pre-existing warnings |
| apps/mobile | `npm --prefix apps/mobile run typecheck`; `npm --prefix apps/mobile test` | typecheck pass; 142 files / 1636 tests |
| `fscp` | `cargo test -p fscp`; `cargo test -p fscp --features fcs2` | 160/0 default; 296/0 fcs2 |
| `flora-client-web` | `cargo test -p flora-client-web --features fscp,fcs2` | 200/0 |
| `flora-client-native` | `cargo test -p flora-client-native --features fcs2` | 95/0 |
| `flora-client-ffi` | `cargo test -p flora-client-ffi --features fcs2` | 67/0 |
| `flora-contracts-schema` | `cargo test -p flora-contracts-schema` | 55/0 |
| `products/fscp` | `npm --prefix products/fscp test` | 302/0 |
| client-core | `npm --prefix packages/flora_client_core test` | 665/5 skip |

Не запускались: GitHub Actions (CI), PG-наборы `FLORA_FCS2_PG=1`, browser/device E2E (кроме живых прогонов волн 136–137), iOS FFI cross-build, FFI/wasm-бюджеты. Эти пункты остаются environment-gated и не объявляются зелёными.

## 7. FCS2-6 remains open

**`FCS2-6` остаётся открытым.** Запись доказывает покрытие доменов и фиксирует остатки, но не выполняет DoD задачи:

1. **Консолидированные v2-векторы не заморожены.** `documents/test-vectors/**` не изменялся; новые векторы не генерировались; заморозка принадлежит owning-задачам и входу W-A/W-B (§10A.5).
2. **Server-validator golden — закрыт (wave 118).** `fscp_v2_wire_validator_v1` создан и потребляется; 56/56 кейсов, byte-identical rerun. Размер артефакта 3 847 014 B принят решением **D71** (2026-12-10): заморозка разрешена под текущим `vectorId`, сжатие не требуется.
3. **PG-only доказательства не закрыты.** Legacy v1 hidden (recovery records) требует PG-фикстуры; organizer route-evidence условен (`FLORA_FCS2_PG=1`), хотя локальный прогон 2/2 записан в readiness §7.
4. **D2D client TTL закрыт (119a).** Клиентский expiry реализован и покрыт типизированными тестами; решение — defense in depth в клиентском nonce, серверный TTL остаётся контрактом §10.4.
5. **G1 workspace-гейты исполнены в wave 117, кроме было-красного deny.** `cargo test --workspace` — 3185/0/7 ignored; workspace clippy — 0; архитектурный валидатор — 79 crates pass; JS/TS — typecheck/lint/test зелёные (root workspaces); `cargo deny check` падал на трёх RUSTSEC в `serde_json 1.0.150`, исправлен bump до 1.0.157 и перепроверен — `advisories ok`; workspace tests/clippy после bump повторены. FFI/wasm/бюджеты остаются environment-gated.
6. **CI не объявлен зелёным**, а `FCS2-G1`/`FCS2-G2` не закрыты; активация v2-only не включена (D15).

Следовательно, эта запись — evidence для ревью и для будущего gate `FCS2-6`, а не closure declaration и не замена `FCS2-G1`.

### Delta 2026-12-11 (waves 117–139)

- **`FCS2-6` остаётся открытым.** Ledger не менялся с wave 122: 85 covered / 3 partial / 2 env-gated / 0 open (90 строк; §2 и аудит §7). Открытых GAP нет, но partial и env-gated остатки ниже блокируют closure.
- **Консолидированный набор зависит от `FCS2-5a`/`FCS2-5b`.** Волны 128–138 добавили срезы: checked receive (128a), web/native anchors (128b/128c), web checked facade (129a/130a), durable web anchors (131a), identity warnings UI (132a/135b), safety-number foundation и модалку (132b/133a/133b), bridge schema v8 и mobile verdict (134a/134b), rebind-код −12 (135a), non-persisting preview (137a/137b), mobile safety service (138a). При этом `FCS2-5a`/`FCS2-5b` остаются открытыми: mobile UI/FFI surfacing, browser rebind, registry anchor. Консолидированные векторы исполняются после web/mobile wiring, поэтому набор не заморожен.
- **Server-validator golden заморожен по D71.** Freeze покрывает только `fscp_v2_wire_validator_v1` (3 847 014 B, SHA-256 `580fc245…`; §5); остальные v2-векторы не заморожены.
- **PG-only остатки.** Legacy v1 hidden в recovery records (`current recovery record`, `fscp_v2_recovery_records`) требует PG-фикстуры; organizer route evidence (`organizer/organizer server/client verify`, `fscp_v2_organizer*`) исполняется только при `FLORA_FCS2_PG=1`. PG-наборы не входили в гейты волн 117–139; локальный PostgreSQL поднимался только для browser E2E wave 136. Запись readiness §7 (organizer 2/2, 2026-12-09) остаётся локальной и не является CI-доказательством.
- **Post-G2.** `fscp_v2_d2d_subset_transfer` (transfer/completion/partial-failure/TTL) остаётся за D64/D67; группы и franking исключены D17/D68.
- **`FCS2-G1`/`FCS2-G2` открыты.** Wave 139 baseline прогнал workspace-гейты (§6.1), но G1 остаётся environment-gated по FFI/wasm/бюджетам, device/PG/browser E2E; G2: human-only cutover (D15/D50–D52).
- **CI не подтверждён.** GitHub Actions не запускался; зелёные только локальные прогоны из §6.1. D71 требует independent review (FCS2-G1 panel).
- **Проверка freeze на диске.** На 2026-12-11 рабочая копия была LF и совпадала с blob (`sha256sum` = `580fc245…`, 3 847 014 B). При checkout с `core.autocrlf` Git предупреждает о замене LF на CRLF, поэтому freeze проверяется по blob-командам из §5, а не по `sha256sum` checkout-формы.
