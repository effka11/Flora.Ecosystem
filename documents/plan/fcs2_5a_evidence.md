# FCS2-5a evidence — budgets, web v2 path, import scans, exact strings, E2E/FSM matrix

Status: evidence recorded 2026-12-01, re-measured 2026-12-04. Scope: `5a-evidence` exit (budgets +
E2E evidence), the `FCS2-3a-1b` cutover matrix and the `5a-web` slice-2 surface. This document
records what is machine-checked in the repository and what stays an environment-gated or operator
step; it does not invent a green result for a run that did not happen.

## 1. Budgets

Re-measured 2026-12-04 with the commands the plan names, plus the served shape (the artifact is
built with the additive `bindings` feature and post-processed by `wasm-bindgen 0.2.126`):

| Profile | Command | raw | gzip (9) | brotli |
|---|---|---|---|---|
| `fscp` | `cargo build -p flora-client-web --target wasm32-unknown-unknown --release --features fscp` | 678 953 B | 138 510 B | 85 122 B |
| `fscp,fcs2` | same with `--features fscp,fcs2` | 1 692 144 B | 482 728 B | 337 957 B |
| `fscp,bindings` | same with `--features fscp,bindings`, then `wasm-bindgen --target web` | 1 730 627 B | 570 921 B | 427 589 B |
| `fscp,fcs2,bindings` | same with `--features fscp,fcs2,bindings`, then `wasm-bindgen --target web` | 2 428 031 B | 761 642 B | 553 993 B |

Delta of the served shape (`fscp,bindings` → `fscp,fcs2,bindings`): +697 404 B raw (+40.3 %),
+190 721 B gzip (+33.4 %), +126 404 B brotli (+29.6 %). The delta is the FCS-2 feature set itself:
`fcs2` enables `fscp-core/fcs2` + `fscp-crypto/fcs2` (PQXDH, ML-KEM-768, ML-DSA-65) and `ml-dsa` on
top of `fscp`, plus the directed-session orchestration and the `FscpV2Handle` entry.

Two families are listed because they answer different questions: the plain `cargo` rows are the
exact commands the plan names, and the `bindings` rows are the shape the browser loads (`fscp` is
shipped with the additive `bindings` feature). The budget applies to the served shape, so that row
is the comparison of record: 761 642 B gzip / 553 993 B brotli, under the `fscp` budget of ≤ 1.1 MB
compressed.

`node tools/check_client_web_features.mjs`: feature map exact (`default`, `bindings`, `core`,
`fscp`, `fcs2`), 4 host profiles and 4 wasm32 profiles built, the `core` profile links no FSCP
crate and no `[native-session]` feature.

Historical, not current: the checked-in artifact `apps/web/public/flora-client/fscp/flora_client_web_bg.wasm`
(2026-12-02) is 1 757 488 B raw / 579 806 B gzip / 433 184 B brotli and its `.d.ts` has no
`FscpV2Handle` — it predates the v2 facade. The wave baseline quoted in `execution_record.md`
(2026-11-30: 980 612 B / 328 602 B gzip, +1.57 % over `fscp`) predates the full facade as well.
Rebuilding the checked-in artifact is a residual (§6), not a green result.

## 2. Web v2 path inventory (`5a-web` slice 2)

| Layer | File | Surface |
|---|---|---|
| Kernel orchestration | `products/flora_client/crates/flora_client_fscp/src/v2.rs` | `gate_inbound_dm_v2`, `record_opened_inbound_dm_v2`, `persist_outbound_send_v2`, `retry_outbound_send_v2`, `acknowledge_outbound_send_v2`, `send_dm_v2`, `receive_dm_v2`, `establish_outbound_session_v2`, `establish_inbound_session_v2`, `import_active_device_v2`/`import_pending_device_v2`/`load_active_device_v2`, `store_sealed_account_identity_v2` |
| Device material | `products/flora_client/crates/flora_client_fscp/src/v2_material.rs` | `FscpV2DeviceMaterialV2` (`generate`, `from_parts`, `active_device_bundle`, `pending_device_bundle`, `establish_outbound_session`, `establish_inbound_session`), `FscpV2DeviceMaterialSpecV2` |
| Realm-local store | `products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | `WebFscpV2Store` over `RefCell`, ports `FscpV2ReplayStore`/`FscpV2OutboxStore`/`FscpV2DeviceStore`/`FscpV2SessionStore`, `WebFscpV2StoreError` (`EmptyOwner`, `ForeignOwner`, `Borrowed`, `MaterialExists`, `DeviceMaterial`) |
| Facade | `products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs` | `WebFscpV2FacadeError` + frozen `WebFscpV2FacadeErrorCode` 1–9, closed JSON DTOs (`WebV2MaterialSpec`, `WebV2InboundRequest`, `WebV2SendRequest`/`WebV2SendRecipient`, `WebV2ReceiveRequest`, `WebV2DeviceRef`, `WebV2Handshake`), entries `ensure_material`, `establish_outbound_session(_with_rng)`, `establish_inbound_session`, `send_dm(_with_rng)`, `receive_dm(_with_rng)` |
| Wasm entry | same file, `mod wasm` (`cfg(all(feature = "fcs2", target_arch = "wasm32"))`) | `#[wasm_bindgen] FscpV2Handle` — `new(ownerUserUuid)`, `ensure_material(spec_json)`, `establish_outbound(bundle_json, oneTimePreKeyId)`, `establish_inbound(request_json)`, `send_dm(request_json)`, `receive_dm(request_json)`; JSON in/out, errors are `JsValue::from_f64(code)` |
| Re-export | `products/flora_client/crates/flora_client_web/src/web/mod.rs` | `pub use fscp_v2_facade::FscpV2Handle` (wasm32 + `fcs2` only) |

Shape guarantees the tests hold: every request is a closed camelCase object (`reject_unknown`,
`required_*` helpers), so an unknown key, a missing field or a wrong JSON type is `Malformed` before
the kernel sees it; `plaintext` must be an object; a `receiveDm` outcome this build does not know is
`Malformed("outcome")`, never reported as opened; `Debug` for requests and outcomes redacts
`plaintext`/`wire`.

## 3. Import scans

| Scan | Command | Result |
|---|---|---|
| chat has no TypeScript FSCP crypto | `npm run check:chat-fscp` | 63 chat + 53 non-chat files scanned, 0 violations (+ 15 `node:test` cases) |
| FSCP crate purity | `node tools/check_fscp_purity.mjs` | 3 crates, 130 files, 0 violations |
| v1 symbols in Rust v2 paths | `grep -rn "fscp1:\|FSCP_WIRE_PREFIX\|buildFscpWireEnvelope\|decryptFscpWireEnvelope" products/fscp/crates/fscp_core/src/v2 products/fscp/crates/fscp_crypto/src/v2 products/fscp/crates/fscp_client/src/v2` | only `preview_tests.rs:114` — the negative case asserting that the v2 preview digest rejects a `fscp1:` wire |
| v1 symbols in server v2 paths | `grep -rn "fscp1:\|v1::\|crate::envelope::" products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2 products/flora_social/crates/modules/flora_messaging/src/infrastructure/fscp_v2.rs` | no matches |
| banned storage/preview tokens in the web v2 modules | `grep -rn "localStorage\|local_storage\|sessionStorage\|session_storage\|previewKey\|preview_key\|fscpnp2:" products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | no matches in production code |
| v1 symbols in the web v2 modules | `grep -rn "fscp1:\|FSCP_WIRE_PREFIX\|buildFscpWireEnvelope\|decryptFscpWireEnvelope" products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | no matches |

The same banned-token scan over the v2 test files hits only `preview_key: None` in the device-bundle
builders (`tests/fscp_v2_facade.rs:151`, `:176`, `tests/fscp_v2_store.rs:150`) — that is the web
device publishing `previewKey: null`, not a preview surface.

The chat gate is wired into `npm run ci` (`check:chat-fscp`); the purity gate is its own script; the
remaining scans are documented here and reproducible with the commands above. The banned-token scan
over the v2 production modules is a documented grep, not a CI gate.

Realm-local storage is by design, not an oversight: `WebFscpV2Store` lives in a single-realm
`RefCell` and states that a reload is “nothing stored yet”, never a plaintext write; the encrypted
IndexedDB profile behind the same ports is the durability adapter and is not in this slice.

## 4. Error mapping, exact strings and safety number

| Requirement | Test | Location |
|---|---|---|
| The one decrypt error text, no em dash/brackets/period | `returns the exact canonical text, with no em dash, brackets or period`; `FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать"` | `packages/flora_client_core/src/fscp/wasm.test.ts` |
| Every v1 decrypt-class code maps to the text; other codes stay typed | `maps every decrypt-class code to the canonical text`; `leaves non-decrypt codes to their typed flows` | same |
| A failure carrying a facade code is converted as-is | `accepts the code of a FscpFacadeError as-is` | same |
| Safety number v2 over both identity/epoch pairs | `describe("safetyNumberV2")` — code 22 and the forwarding of both pairs; the SHA-512/128 hex derivation itself is tested on the Rust side (`fscp-client` v2 safety tests) | same |
| No plaintext key storage on the web path | `the_module_has_no_plaintext_key_storage_and_no_preview_surface` | `products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs` |
| `previewKey: null` for a web device | `a_web_device_bundle_publishes_a_null_preview_key` (golden `verification.previewKey == null`) | same |
| Export surface frozen | `the_wasm_exports_are_the_expected_set`; artifact test | same / `wasm.test.ts` |

Decrypt-class mapping in detail:

- v1 facade codes (`FSCP_FACADE_ERROR_CODES`) 3–11 — `notFscpWire`, `malformedEnvelope`,
  `signatureMissing`, `signatureInvalid`, `noRecipientEntry`, `rkeUnwrapFailed`,
  `bodyDecryptFailed`, `malformedPlaintext`, `senderMismatch` — are exactly the list
  `FSCP_DECRYPT_ERROR_CODES`; `fscpDecryptErrorText(code)` returns the canonical text for them and
  `null` for everything else (build, sealed-storage, replay, owner, safety-number, unknown codes).
- The v2 facade throws its own frozen numeric codes 1–9 (`Store`, `Material`, `Session`, `Send`,
  `Receive`, `Bundle`, `Malformed`, `Crypto`, `MissingDeviceMaterial`) as `JsValue` numbers; the
  kernel’s decrypt refusals arrive inside `Receive`, and a malformed crypto field inside `Crypto`.
  The canonical text is applied by the caller, not by Rust; the v2 → text mapping is not wired
  because `FscpV2Handle` has no TS wrapper yet (§6).

## 5. `FCS2-3a-1b` cutover / FSM matrix

The server lifecycle is covered branch-by-branch on the in-memory store
(`application::fscp_v2::tests::lifecycle_tests`) and the SQL semantics on PostgreSQL
(`tests/fscp_v2_pg.rs`, env-gated by `FLORA_FCS2_PG=1`; CI runs it with a bootstrapped database);
the crate's `fcs2` lib suite runs in that profile too. The HTTP+DB cutover journey lives in
`http::route_tests::fcs2_pg` (8 PG journeys + 1 no-PG fixture validator, same env gate; the
`v1 account → v2` path is `existing_v1_account_bootstrap_with_step_up_keeps_v1_rows`). The matrix
below is the composed evidence; the v1→v2 journey is not re-measured in this document.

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

## 6. What this evidence does not claim

- **The shipped artifact does not contain the v2 surface yet.** `apps/web/public/flora-client/fscp/`
  (2026-12-02) has `fscp_safety_number_v2` but no `FscpV2Handle`; rebuilding it with
  `tsx ./scripts/build_flora_client_wasm.ts fscp fcs2` is a required step outside this record.
- **`FscpV2Handle` is not in the Stage 2B export allowlist.** `the_wasm_exports_are_the_expected_set`
  pins the `fscp_*` function set only; the handle is a `#[wasm_bindgen]` class in a separate module
  and the allowlist for it is still open.
- **No UI wiring.** Nothing under `apps/web` imports `FscpV2Handle`; the chat stays on the v1 wire
  until `FCS2-7a`, and the runtime cutover flag (`D15`) stays off.
- **No durable v2 store on the web.** `WebFscpV2Store` is realm-local; the encrypted IndexedDB
  profile behind the same ports is a later slice, so a reload is an empty store.
- **No browser E2E for the v2 chat surface.** The HTTP+DB cutover journeys cover `NotInitialized`,
  `Active`, `Locked` and `ActiveNewEpoch` starting states plus pending→approve→active; their
  PostgreSQL execution is CI-only evidence (no local listener in the agent environment), and no
  staging E2E exists yet.
- **No Node instantiate/startup timing** was re-measured; the earlier `FCS2-2` baseline predates the
  full facade, so only the artifact budgets above are current.
- Web preview is unsupported by design (`D28`): generic push, no web preview code or tests.
- Franking v2 receipt/server keys are deferred post-G2 (`D68`); only disable-only evidence exists.
- Durable replay/outbox store and v2 read wiring remain open residuals; mobile UI is the `P7-4b`
  human gate.
- `FCS2-5a`, `FCS2-5b`, `FCS2-G1`/`G2` stay open.
