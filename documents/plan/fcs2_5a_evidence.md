# FCS2-5a evidence — budgets, import scans, exact strings, E2E/FSM matrix

Status: evidence recorded 2026-12-01. Scope: `5a-evidence` exit (budgets + E2E evidence) and the
`FCS2-3a-1b` cutover matrix. This document records what is machine-checked in the repository and
what stays an environment-gated or operator step; it does not invent a green result for a run that
did not happen.

## 1. Budgets

Checked-in wasm artifact `apps/web/public/flora-client/fscp/flora_client_web_bg.wasm` (ABI 5,
built with `fscp,fcs2`):

| Metric | Value | Budget | Result |
|---|---|---|---|
| raw | 1 688 143 B | — | — |
| gzip (level 9) | 560 735 B | — | — |
| brotli | 422 692 B | `fscp` ≤ 1.1 MB compressed | pass |

`node tools/check_client_web_features.mjs`: feature map exact (`default`, `bindings`, `core`,
`fscp`, `fcs2`), 4 host profiles and 4 wasm32 profiles built, the `core` profile links no FSCP
crate and no `[native-session]` feature. The artifact export list is pinned by
`packages/flora_client_core/src/fscp/wasm.test.ts` (“the checked-in artifact matches this
wrapper”: every wrapper export is declared, no export returns backup plaintext).

Not re-measured here: Node instantiate/startup timing. The earlier `FCS2-2` baseline (980 612 B /
328 602 B gzip) predates the full facade, so the current artifact is compared against the
`P6-3a` budget only; an absolute startup delta needs a separate ADR.

## 2. Import scans

| Scan | Command | Result |
|---|---|---|
| chat has no TypeScript FSCP crypto | `npm run check:chat-fscp` | 66 files scanned, 0 violations (+ 11 self-test cases) |
| FSCP crate purity | `node tools/check_fscp_purity.mjs` | 3 crates, 128 files, 0 violations |
| v1 symbols in Rust v2 paths | `grep -rn "fscp1:\|FSCP_WIRE_PREFIX\|buildFscpWireEnvelope\|decryptFscpWireEnvelope" products/fscp/crates/fscp_core/src/v2 products/fscp/crates/fscp_crypto/src/v2 products/fscp/crates/fscp_client/src/v2` | only `preview_tests.rs:114` — the negative case asserting that the v2 preview digest rejects a `fscp1:` wire |
| v1 symbols in server v2 paths | `grep -rn "fscp1:\|v1::\|crate::envelope::" products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2 products/flora_social/crates/modules/flora_messaging/src/infrastructure/fscp_v2.rs` | no matches |

The chat gate is wired into `npm run ci` (`check:chat-fscp`); the other two scans are documented
here and reproducible with the commands above.

## 3. Exact strings, storage and safety number

| Requirement | Test | Location |
|---|---|---|
| The one decrypt error text, no em dash/brackets/period | `returns the exact canonical text, with no em dash, brackets or period`; `FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать"` | `packages/flora_client_core/src/fscp/wasm.test.ts` |
| Every decrypt-class code maps to the text; other codes stay typed | `maps every decrypt-class code to the canonical text`; `leaves non-decrypt codes to their typed flows` | same |
| Safety number v2 over both identity/epoch pairs | `describe("safetyNumberV2")` — code 22 and the forwarding of both pairs; the SHA-512/128 hex derivation itself is tested on the Rust side (`fscp-client` v2 safety tests) | same |
| No plaintext key storage on the web path | `the_module_has_no_plaintext_key_storage_and_no_preview_surface` | `products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs` |
| `previewKey: null` for a web device | `a_web_device_bundle_publishes_a_null_preview_key` (golden `verification.previewKey == null`) | same |
| Export surface frozen | `the_wasm_exports_are_the_expected_set`; artifact test | same / `wasm.test.ts` |

## 4. `FCS2-3a-1b` cutover / FSM matrix

The server lifecycle is covered branch-by-branch on the in-memory store
(`application::fscp_v2::tests::lifecycle_tests`) and the SQL semantics on PostgreSQL
(`tests/fscp_v2_pg.rs`, env-gated by `FLORA_FCS2_PG=1`; CI runs it with a bootstrapped database);
`flora-messaging` has 231 `fcs2` lib tests. The HTTP+DB cutover journey lives in
`http::route_tests::fcs2_pg` (8 PG journeys + 1 no-PG fixture validator, same env gate; the
`v1 account → v2` path is `existing_v1_account_bootstrap_with_step_up_keeps_v1_rows`). The matrix
below is the composed evidence.

| Scenario | FSM / service test (in-memory) | PostgreSQL test (env-gated) |
|---|---|---|
| New v2 account init, `NotInitialized` → `Active`, no step-up | `new_account_init_needs_no_step_up`; `b1_init_not_initialized_to_active_unlocks_bundle_approve_and_key_backup` | `create_epoch_applies_the_not_initialized_to_active_transition`; `new_v2_account_bootstrap_moves_not_initialized_to_active` (HTTP) |
| Existing v1 account in `Active` → v2 bootstrap, fresh step-up required | `bootstrap_from_active_requires_step_up` (positive and negative) | `create_epoch_state_cas_miss_rolls_back_the_epoch_and_backup` (transaction/CAS); `existing_v1_account_bootstrap_with_step_up_keeps_v1_rows`, `active_bootstrap_without_step_up_is_forbidden` (HTTP) |
| `Locked` / `ActiveNewEpoch` bootstrap | `b1_rotation_locked_to_active_new_epoch_allows_device_and_backup_writes` | `normal_rotation_locks_the_previous_primary_and_starts_the_new_epoch_at_revision_one`; `locked_bootstrap_with_recovery_session_moves_to_active_new_epoch`, `active_new_epoch_bootstrap_needs_recovery_and_keeps_the_state` (HTTP) |
| Normal rotation with a recovery session; non-`Locked` and stale sessions refused | `golden_normal_rotation_is_refused_outside_locked_with_a_primary_epoch`; `golden_normal_rotation_requires_fresh_recovery_not_a_step_up_token`; `golden_normal_rotation_rejects_unknown_expired_or_foreign_recovery_sessions`; `rotation_without_recovery_session_is_rejected` | `normal_rotation_cas_miss_rolls_back_the_lock_and_the_revocation`; `locked_rotation_with_recovery_session_locks_the_previous_epoch` (HTTP) |
| `Recovering` / `Frozen` refusal | state-list assertions in `golden_normal_rotation_is_refused_outside_locked_with_a_primary_epoch` and the first-recovery test `unlock_complete_first_recovery_creates_the_identity_row` | state guard inside `create_epoch_*` |
| Repeat bootstrap / exact replay / different body conflict | `epoch_exact_replay_is_idempotent_and_different_body_conflicts` | `create_epoch_state_cas_miss_rolls_back_the_epoch_and_backup`; `second_bootstrap_on_an_active_account_is_refused` (HTTP) |
| Pending → approve → active bundle; pending cap 16 / TTL | `pending_enrollment_writes_and_caps_at_sixteen` (pending write + D42 revision conflict); `pending_cap_rejects_the_seventeenth_device`; `stale_pending_devices_are_reaped_and_free_a_slot`; `approve_v2_then_active_bundle_publishes`; `approve_v2_with_a_foreign_signature_is_rejected`; `active_bundle_requires_pending_and_approve` | `device_bundle_requires_the_approval_row_before_going_active`; `pending_bundle_goes_active_only_after_an_active_device_approves` (HTTP) |
| First recovery without a primary epoch; `unlock-complete` creates it | `unlock_complete_first_recovery_creates_the_identity_row`; `b2_recovery_backup_get_without_a_primary_epoch_serves_the_stored_record` | `unlock_complete_without_an_epoch_row_creates_the_primary_and_moves_the_fsm` |
| D2D single envelope (G1/G2) | `approve_builds_and_verifies_both_halves`; `d2d_builds_and_opens_to_the_same_material` (`fscp-client` v2) | `d2d_single_envelope_replay_conflicts_and_keeps_one_slot` |
| Key backup revision CAS, watermark, identity propagation | `key_backup_cas_and_manifest_roundtrip`; `key_backup_manifest_hash_mismatch_and_below_watermark`; `key_backup_identity_conflict_and_epoch_mismatch` | `key_backup_revision_cas_and_identity_status_propagation` |

Local run behaviour: without `FLORA_FCS2_PG=1` the PostgreSQL suites are no-ops (skip). CI runs
the FCS-2 messaging store suite (`tests/fscp_v2_pg.rs`) and the lib-level HTTP journeys
(`http::route_tests::fcs2_pg`) with `FLORA_FCS2_PG=1`, and the organizer PG suite; the default
workspace step runs `tests/fcs2_4b_evidence.rs` (its `fcs2`-only case is exercised by the local
`fcs2` profile). The franking (`FLORA_FRANKING_PG`) and device-registry (`FLORA_DEVICE_PG`) suites
stay local/operator-only. The in-memory lifecycle suite runs unconditionally in the `fcs2`
profile.

## 5. What this evidence does not claim

- No browser E2E for the v2 chat surface: the runtime behaviour stays behind the disabled cutover
  flag (`D15`), and the web chat is still on the v1 wire until `FCS2-7a`.
- The HTTP+DB cutover journeys cover `NotInitialized`, `Active`, `Locked` and `ActiveNewEpoch`
  starting states plus pending→approve→active; their PostgreSQL execution is CI-only evidence (no
  local listener in the agent environment), and no staging E2E exists yet.
- Web preview is unsupported by design (`D28`): generic push, no web preview code or tests.
- Franking v2 receipt/server keys are deferred post-G2 (`D68`); only disable-only evidence exists.
- Durable replay/outbox store and v2 read wiring remain open residuals outside this evidence.
