# FCS2-5a evidence — budgets, web v2 path, import scans, exact strings, E2E/FSM matrix

Status: evidence recorded 2026-12-01, re-measured 2026-12-05 after the bootstrap wasm entry
(`5a-web` slices 18–20b: bootstrap host orchestration, web epoch-state vaults, `postEpochs` adapter
and the `bootstrap_epoch`/`bootstrap_discard` exports). Scope: `5a-evidence` exit (budgets + E2E
evidence), the `FCS2-3a-1b` cutover matrix and the `5a-web` surface through slice 20b. This document
records what is machine-checked in the repository, what was driven in a real browser, and what stays
an environment-gated or operator step; it does not invent a green result for a run that did not
happen.

## 1. Budgets

Re-measured 2026-12-05 with the commands the plan names, plus the served shape (the artifact is
built with the additive `bindings` feature and post-processed by `wasm-bindgen 0.2.126`); gzip and
brotli sizes are node `zlib` defaults:

| Profile | Command | raw | gzip (9) | brotli |
|---|---|---|---|---|
| `fscp` | `cargo build -p flora-client-web --target wasm32-unknown-unknown --release --features fscp` | 678 953 B | 138 510 B | 85 122 B |
| `fscp,fcs2` | same with `--features fscp,fcs2` | 2 005 144 B | 571 071 B | 398 643 B |
| `fscp,bindings` | same with `--features fscp,bindings`, then `wasm-bindgen --target web` | 1 730 627 B | 570 921 B | 427 589 B |
| `fscp,fcs2,bindings` | same with `--features fscp,fcs2,bindings`, then `wasm-bindgen --target web` | 3 006 427 B | 933 798 B | 665 884 B |

Delta of the served shape (`fscp,bindings` → `fscp,fcs2,bindings`): +1 275 800 B raw (+73.7 %),
+362 877 B gzip (+63.6 %), +238 295 B brotli (+55.7 %). The delta is the FCS-2 feature set itself:
`fcs2` enables `fscp-core/fcs2` + `fscp-crypto/fcs2` (PQXDH, ML-KEM-768, ML-DSA-65) and `ml-dsa` on
top of `fscp`, plus the directed-session orchestration and the `FscpV2Handle` entry.

Two families are listed because they answer different questions: the plain `cargo` rows are the
exact commands the plan names, and the `bindings` rows are the shape the browser loads (`fscp` is
shipped with the additive `bindings` feature). The budget applies to the served shape, so that row
is the comparison of record: 933 798 B gzip / 665 884 B brotli, under the `fscp` budget of ≤ 1.1 MB
compressed. Slice 4/5 added the sealed IndexedDB adapter and the durable `open`/`persist` handle
entries: +93 010 B raw / +52 835 B gzip / +35 389 B brotli over the 2026-12-04 served shape. Slice
12a added the `device_bundle` wasm entry that exposes the stored active bundle as the §3.3
envelope copy for `senderDeviceKeyBundle`: +23 390 B raw / +3 960 B gzip / +3 185 B brotli over the
2026-12-05 slice 5 served shape. Slice 13 added the `retry_pending_send` wasm entry that exposes
the kernel persisted-wire retry/ack decision: +21 515 B raw / +7 529 B gzip / +4 158 B brotli over
the 2026-12-05 slice 12a served shape (the plain `fscp,fcs2` row moved +22 275 B raw / +7 286 B
gzip / +4 626 B brotli over the same slice-12a build). Slices 18–20b linked the bootstrap path
(epoch builders, Argon2id first-epoch backup sealing, the web epoch-state vaults and the
`bootstrap_epoch`/`bootstrap_discard` entries): +244 466 B raw / +65 283 B gzip / +46 110 B brotli
over the slice-13 served shape. Slice 68 added the `own_plaintext`/`own_plaintext_for_wire`
entries (local sender copy, §6.3): +49 120 B raw / +21 291 B gzip / +10 622 B brotli over the
2026-12-05 bootstrap served shape (the 891 249 B gzip figure above). Wave 129 added the
`receive_dm_checked` entry (D54 sender-identity check with the local anchor cache; the served row
was re-measured 2026-12-11): +37 173 B raw / +11 209 B gzip / +6 837 B brotli over the wave-68
served shape. Wave 131a moved the sender-identity anchors into the sealed payload
(`STATE_VERSION = 3`) and consolidated the TS handle surface: +10 780 B raw / +5 229 B gzip /
+1 519 B brotli over the wave-129 served shape. Wave 137 added the `receive_dm_preview` entry
(non-persisting chat-list preview): +19 829 B raw / +4 820 B gzip / +4 071 B brotli over the
wave-131 served shape.

`node tools/check_client_web_features.mjs`: feature map exact (`default`, `bindings`, `core`,
`fscp`, `fcs2`), 4 host profiles and 4 wasm32 profiles built, the `core` profile links no FSCP
crate and no `[native-session]` feature.

The checked-in artifact `apps/web/public/flora-client/fscp/flora_client_web_bg.wasm` was rebuilt
on 2026-12-11 by `tsx ./scripts/build_flora_client_wasm.ts fscp fcs2`; its `.d.ts` carries
`FscpV2Handle.open/persist/is_durable/device_bundle/retry_pending_send/bootstrap_epoch/bootstrap_discard/receive_dm_checked/receive_dm_preview`
plus the wave-68 `own_plaintext`/`own_plaintext_for_wire` local sender reads. Historical: the 2026-12-02 artifact (1 757 488 B raw /
579 806 B gzip) predated the v2 facade, and the `execution_record.md` baseline (2026-11-30:
980 612 B / 328 602 B gzip) predated the full facade as well.

## 2. Web v2 path inventory (`5a-web` slice 2)

| Layer | File | Surface |
|---|---|---|
| Kernel orchestration | `products/flora_client/crates/flora_client_fscp/src/v2.rs` | `gate_inbound_dm_v2`, `record_opened_inbound_dm_v2`, `persist_outbound_send_v2`, `retry_outbound_send_v2`, `acknowledge_outbound_send_v2`, `send_dm_v2`, `receive_dm_v2`, `establish_outbound_session_v2`, `establish_inbound_session_v2`, `import_active_device_v2`/`import_pending_device_v2`/`load_active_device_v2`, `store_sealed_account_identity_v2` |
| Device material | `products/flora_client/crates/flora_client_fscp/src/v2_material.rs` | `FscpV2DeviceMaterialV2` (`generate`, `from_parts`, `active_device_bundle`, `pending_device_bundle`, `establish_outbound_session`, `establish_inbound_session`), `FscpV2DeviceMaterialSpecV2` |
| Store | `products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | `WebFscpV2Store` over `RefCell`, ports `FscpV2ReplayStore`/`FscpV2OutboxStore`/`FscpV2DeviceStore`/`FscpV2SessionStore`; realm-local `new` and durable `open`/`persist`/`is_durable` (`WebFscpV2StoreError` adds `NotDurable`, `Unreadable`, `Corrupt`, `UnsupportedVersion`, `Serialization`, `Envelope`, `Persistence` for the durable path); own sent plaintexts (`own_plaintexts`, cap 256, prune by `(createdAt, messageUuid)`, lookups by `messageUuid` and 96-char wire prefix, §6.3 local sender copy) |
| Durable platform | same crate, `web/fscp_v2_persist.rs` | `V2StateSealer`/`V2StateVault`/`V2StatePlatform`, `WebCryptoV2Sealer` (non-extractable DEK `fscp-v2-dek-v1`), `IdbV2Vault` (IndexedDB envelope), `web_v2_platform`; only the sealed `ClientStateEnvelope` reaches the vault; persisted `ownPlaintexts` records (`PersistedOwnPlaintextV2`, strict decode, v1 payloads read with an empty map) |
| Facade | `products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs` | `WebFscpV2FacadeError` + frozen `WebFscpV2FacadeErrorCode` 1–9, closed JSON DTOs (`WebV2MaterialSpec`, `WebV2InboundRequest`, `WebV2SendRequest`/`WebV2SendRecipient`, `WebV2ReceiveRequest`, `WebV2DeviceRef`, `WebV2Handshake`, `WebV2SendAttemptOutcome`/`WebV2SendRetryAction`), entries `ensure_material`, `establish_outbound_session(_with_rng)`, `establish_inbound_session`, `send_dm(_with_rng)` (records the sent plaintext after a successful send), `receive_dm(_with_rng)`, `retry_pending_send`, `own_plaintext`/`own_plaintext_by_wire_prefix` |
| Wasm entry | same file, `mod wasm` (`cfg(all(feature = "fcs2", target_arch = "wasm32"))`) | `#[wasm_bindgen] FscpV2Handle` — realm-local `new(ownerUserUuid)`, durable `open(profileId, ownerUserUuid)`/`persist()`/`is_durable()`, `ensure_material(spec_json)`, `device_bundle()` (verified §3.3 envelope copy for `senderDeviceKeyBundle`), `establish_outbound(bundle_json, oneTimePreKeyId)`, `establish_inbound(request_json)`, `send_dm(request_json)`, `receive_dm(request_json)`, `retry_pending_send(messageUuid, outcome, regeneratedMessageUuid)`, `own_plaintext(messageUuid)`, `own_plaintext_for_wire(wire)`; JSON in/out, errors are `JsValue::from_f64(code)`; the export set is pinned by `the_v2_wasm_exports_are_the_expected_set` |
| Re-export | `products/flora_client/crates/flora_client_web/src/web/mod.rs` | `pub use fscp_v2_facade::FscpV2Handle` (wasm32 + `fcs2` only) |

Shape guarantees the tests hold: every request is a closed camelCase object (`reject_unknown`,
`required_*` helpers), so an unknown key, a missing field or a wrong JSON type is `Malformed` before
the kernel sees it; `plaintext` must be an object; a `receiveDm` outcome this build does not know is
`Malformed("outcome")`, never reported as opened; `Debug` for requests and outcomes redacts
`plaintext`/`wire`.

## 3. Import scans

| Scan | Command | Result |
|---|---|---|
| chat has no TypeScript FSCP crypto | `npm run check:chat-fscp` | 71 chat + 274 non-chat files scanned, 0 violations (+ 24 `node:test` cases) |
| FSCP crate purity | `node tools/check_fscp_purity.mjs` | 3 crates, 130 files, 0 violations |
| v1 symbols in Rust v2 paths | `grep -rn "fscp1:\|FSCP_WIRE_PREFIX\|buildFscpWireEnvelope\|decryptFscpWireEnvelope" products/fscp/crates/fscp_core/src/v2 products/fscp/crates/fscp_crypto/src/v2 products/fscp/crates/fscp_client/src/v2` | only `preview_tests.rs:114` — the negative case asserting that the v2 preview digest rejects a `fscp1:` wire |
| v1 symbols in server v2 paths | `grep -rn "fscp1:\|v1::\|crate::envelope::" products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2 products/flora_social/crates/modules/flora_messaging/src/infrastructure/fscp_v2.rs` | no matches |
| banned storage/preview tokens in the web v2 modules | `grep -rn "localStorage\|local_storage\|sessionStorage\|session_storage\|previewKey\|preview_key\|fscpnp2:" products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | no matches in production code |
| v1 symbols in the web v2 modules | `grep -rn "fscp1:\|FSCP_WIRE_PREFIX\|buildFscpWireEnvelope\|decryptFscpWireEnvelope" products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs products/flora_client/crates/flora_client_web/src/web/fscp_v2_store.rs` | no matches |
| v1 symbols in the TS v2 path | same pattern over `packages/flora_client_core/src/fscp/v2.ts` and `apps/web/lib/fscp/v2_facade.ts` | no matches |
| banned storage/preview tokens in the TS v2 path | same storage/preview pattern over the same two files | no matches |

The same banned-token scan over the v2 test files hits only `preview_key: None` in the device-bundle
builders (`tests/fscp_v2_facade.rs:151`, `:176`, `tests/fscp_v2_store.rs:150`) — that is the web
device publishing `previewKey: null`, not a preview surface.

The chat gate is wired into `npm run ci` (`check:chat-fscp`); the purity gate is its own script; the
remaining scans are documented here and reproducible with the commands above. The banned-token scan
over the v2 production modules is a documented grep, not a CI gate.

`WebFscpV2Store::new` is still realm-local by design (a reload is “nothing stored yet”, never a
plaintext write); the durable path is `WebFscpV2Store::open`/`persist` under the sealed `fscp.v2`
envelope, with the encrypted IndexedDB profile as the durability adapter.

## 4. Error mapping, exact strings and safety number

| Requirement | Test | Location |
|---|---|---|
| The one decrypt error text, no em dash/brackets/period | `returns the exact canonical text, with no em dash, brackets or period`; `FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать"` | `packages/flora_client_core/src/fscp/wasm.test.ts` |
| Every v1 decrypt-class code maps to the text; other codes stay typed | `maps every decrypt-class code to the canonical text`; `leaves non-decrypt codes to their typed flows` | same |
| A failure carrying a facade code is converted as-is | `accepts the code of a FscpFacadeError as-is` | same |
| Every v2 decrypt-class code maps to the text; typed v2 flows stay `null` | `maps receive and crypto onto the shared decrypt text`; `returns null for a typed flow, a load failure and an absent code`; UI wrapper `v2UiDecryptText` test | `packages/flora_client_core/src/fscp/v2.test.ts`; `apps/web/lib/fscp/v2_facade.test.ts` |
| Legacy `[ не удалось расшифровать ]` replaced by the canonical text on the web/shared/Rust preview path | web constants alias `FSCP_DECRYPT_ERROR_TEXT`; exact-string preview test | `group_list_preview.test.ts`; `group_preview.rs` test |
| Safety number v2 over both identity/epoch pairs | `describe("safetyNumberV2")` — code 22 and the forwarding of both pairs; the SHA-512/128 hex derivation itself is tested on the Rust side (`fscp-client` v2 safety tests) | same |
| No plaintext key storage on the web path | `the_module_has_no_plaintext_key_storage_and_no_preview_surface` | `products/flora_client/crates/flora_client_web/src/web/fscp_facade.rs` |
| `previewKey: null` for a web device | `a_web_device_bundle_publishes_a_null_preview_key` (golden `verification.previewKey == null`) | same |
| Export surface frozen | `the_wasm_exports_are_the_expected_set`; artifact test | same / `wasm.test.ts` |
| Persisted-wire retry/ack: outcome → action, storage → `Store`, unknown outcome/missing record/invalid rebuild → `Malformed`, no new numeric code | `transport_failure_resends_the_byte_identical_persisted_wire`; `ack_clears_the_stored_wire_and_the_next_retry_is_malformed`; `recipients_incomplete_requires_a_fresh_message_uuid_to_rebuild`; `conflict_and_rejection_fail_with_their_stable_codes`; `an_unknown_outcome_and_an_ack_before_any_send_are_malformed`; TS `describe("retryPendingSend")` | `products/flora_client/crates/flora_client_web/tests/fscp_v2_facade.rs`; `packages/flora_client_core/src/fscp/v2.test.ts` |

Decrypt-class mapping in detail:

- v1 facade codes (`FSCP_FACADE_ERROR_CODES`) 3–11 — `notFscpWire`, `malformedEnvelope`,
  `signatureMissing`, `signatureInvalid`, `noRecipientEntry`, `rkeUnwrapFailed`,
  `bodyDecryptFailed`, `malformedPlaintext`, `senderMismatch` — are exactly the list
  `FSCP_DECRYPT_ERROR_CODES`; `fscpDecryptErrorText(code)` returns the canonical text for them and
  `null` for everything else (build, sealed-storage, replay, owner, safety-number, unknown codes).
- The v2 facade throws its own frozen numeric codes 1–9 (`Store`, `Material`, `Session`, `Send`,
  `Receive`, `Bundle`, `Malformed`, `Crypto`, `MissingDeviceMaterial`) as `JsValue` numbers; the
  kernel’s decrypt refusals arrive inside `Receive`, and a malformed crypto field inside `Crypto`.
  The canonical text is applied by the caller, not by Rust; the v2 → text mapping is
  `fscpV2DecryptErrorText` in `@flora/client-core/fscp/v2` (and `v2UiDecryptText` in
  `apps/web/lib/fscp/v2_facade.ts`), applied by the consumer.
- Persisted-wire retry/ack adds no numeric code. `retry_pending_send` maps the kernel
  `retry_outbound_send_v2` decision onto the closed JSON `{ action, messageUuid, newMessageUuid,
  wire, code }`: `acked` → `clearStored` (record cleared); `transportFailure` →
  `retryPersistedWire` with the byte-identical stored wire (record kept for a second retry);
  `recipientsIncomplete` with a fresh regenerated id → `rebuild { newMessageUuid }` (old wire
  cleared), with the stored id → `Malformed`; `messageUuidConflict` → `fail { code:
  "message_uuid_conflict" }`; `rejected` → `fail { code: "envelope_rejected" }`. A kernel
  `Storage` error is `Store` (code 1); `MissingPersistedSend`/`AlreadyAcknowledged`/
  `MessageUuidNotRegenerated` and an unknown outcome string are `Malformed` (code 7). The TS
  parser rejects an unknown/extra/missing key, a wrong type, a resend without a wire, a rebuild
  without `newMessageUuid` and a fail without `code` as `malformed`.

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

- **The shipped artifact carries the v2 surface**, rebuilt 2026-12-05; the earlier gap is closed.
- **`FscpV2Handle` has its own export allowlist** (`the_v2_wasm_exports_are_the_expected_set`,
  source scan over `mod wasm`); the `fscp_*` function allowlist is unchanged and still separate.
- **Bootstrap UI is wired; the chat default is unchanged.** The gate lives in
  `apps/web/app/_dashboard/v2_bootstrap_gate.tsx` and drives `lib/fscp/v2_bootstrap_gate.ts` →
  `lib/fscp/v2_bootstrap.ts` (step-up, boot modal with the formal data-loss acknowledgement,
  device identity, send-failure trigger); `locked`/`active_new_epoch` render the in-modal
  account-recovery wizard (`v2_bootstrap_recovery_form.tsx` over `v2_bootstrap_recovery.ts`: v1
  password reset, fresh login, then bootstrap with the completion token held only in memory). No
  file imports `FscpV2Handle` directly: the TS consumers go through `lib/fscp/v2_facade.ts` /
  `lib/fscp/facade.ts`, and the chat's v2 dispatch falls back to the v1 wire on
  `unsupported_suite` until the `fcs2` profile is activated (`FCS2-7a`). The mobile decrypt labels
  still carry `[ не удалось расшифровать ]` (`5b-mobile`).
- **No browser E2E for the v2 chat surface.** The handle was driven in a real browser (Chromium via
  Playwright, local Next dev server, `http://localhost:3000/feed`): `FscpV2Handle.open` → `durable
  === true` → `ensure_material` → `persist` → full page reload → `open` restored the same
  `deviceKeyId` → second `persist` succeeded; a realm-local `new` handle rejected `persist` with
  code 1 (`Store`), and re-opening the profile under a foreign owner rejected with code 1. The
  chat-level E2E (conversations/thread through the handle) and the HTTP+DB cutover journeys remain
  CI/staging evidence: their PostgreSQL execution is CI-only (no local listener in the agent
  environment), and no staging E2E exists yet.
- **No Node instantiate/startup timing** was re-measured; the earlier `FCS2-2` baseline predates the
  full facade, so only the artifact budgets above are current.
- Web preview is unsupported by design (`D28`): generic push, no web preview code or tests.
- Franking v2 receipt/server keys are deferred post-G2 (`D68`); only disable-only evidence exists.
- The v2 chat E2E and the interactive browser smoke of the bootstrap gate (including the recovery
  wizard) remain open residuals; mobile UI is the `P7-4b` human gate. The 2026-12-06 local-stack
  run closed the two-way chat part: fresh bootstrap with an OPK pool, text and photo in both
  directions, list previews and own bubbles after reload (own plaintext comes from the sealed
  store, §6.3; see the wave-68 log line).
- The local sender copy is bounded: 256 records per owner device, pruned by `createdAt`. Own
  messages sent before the feature and own messages older than the window fall back to `receive`
  and show the decrypt-failure label (accepted §18 history loss). The stored plaintext sits inside
  the same AEAD envelope as the keys, not in a second store, and is not part of key backup.
  Bootstrap and rotation keep the records (local read history); wipe drops them with the profile.
- The server persists its own thread `messageUuid`, which differs from the `messageUuid` inside the
  accepted wire; the local lookup therefore keys on the wire prefix, with the row id only as a
  first try. A future server change that stops echoing the exact wire would break the index.
- A 2026-12-11 local-stack browser run (Chromium via Playwright MCP, PostgreSQL on host port
  55432, `flora-api --features fcs2` on :5290, `next dev` on :3000) closed the D54 surfacing
  smoke: the first-contact banner and the safety-number modal rendered in a real two-account DM,
  the number matched on both sides and survived a reload. Details, the dedupe/reload evidence and
  the preview-first gap found by that run (fixed in wave 137) are in §7.

## 7. D54 sender-identity check and surfacing (waves 128–135)

Scope: the checked receive, its anchors and the user-visible surfacing on web and on the mobile
bridge. The artifact budget did not change with this slice; §1 remains the budget of record.

| Requirement | Mechanism | Test location |
|---|---|---|
| Replay is decided before anchors; a rebind rejects with zero session reads/writes, no plaintext and no stored record | `receive_dm_checked_v2`: gate → verify → anchors → bundle check → shared fresh-open tail | `products/flora_client/crates/flora_client_fscp/tests/v2_checked_receive.rs` (7, real PQXDH/ratchet/AEAD) |
| Web anchors are durable and owner-bound; a reopen restores them | sealed payload `STATE_VERSION = 3`, strict `senderIdentityAnchors` (canonical UUIDs, unpadded base64url 32 B / 1952 B, duplicate → `Corrupt`, v1/v2 with anchors → `Corrupt`, sorted encode) | `flora_client_web/tests/fscp_v2_epoch_state.rs`, `fscp_v2_identity_anchors.rs`, E2E anchor → persist → reopen → `Bound` in `fscp_v2_checked_receive.rs` |
| Native anchors are process-local and the native receive performs the same D54 check | `identity_anchors` in `NativeV2State`, private snapshot source for the `&mut` checked call, anchor written only after a fresh `Opened` | `flora_client_native/tests/fscp_v2_checked_receive.rs` (10), `fscp_v2_identity_anchors.rs` (5) |
| The production web read path uses the checked entry and keeps its public answer | `receiveV2` → `receiveDmChecked`; `firstContact`/rebind queued as data; code 11 → `bodyDecryptFailed` canonical text | `apps/web/lib/fscp/v2_facade.test.ts` (queue, drain, owner isolation), `facade.test.ts` (code 11) |
| Preview reads never bind an identity or consume replay | `receive_dm_preview` runs the checked receive against a realm-local snapshot of the store and discards it (no anchor, replay row, session advance or persist); the rendered thread stays the single durable accept | `flora_client_web/tests/fscp_v2_preview.rs` (4), `apps/web/lib/fscp/v2_facade.test.ts`, `facade.test.ts`, `messages_list_preview_queue.test.ts` |
| Notices reach the chat UI once per `(peer, device, kind)` | process-local emitter, drain-seeded hook, in-flow `role="alert"` banner in the open DM, «Проверить код» opens the safety-number modal | `apps/web/lib/fscp/v2_identity_warning_events.test.ts`, `apps/web/app/(dashboard)/messages/messages_identity_warnings.test.ts` |
| Safety number v2 in the web modal, no silent v1 downgrade | portable readers in `products/fscp/ts/src/account_identity_v2.ts`; `safetyNumberV2` stateless wrapper; v2 chosen when the peer identity exists, otherwise legacy v1 | `products/fscp/ts/src/account_identity_v2.test.ts` (16), `apps/web/lib/fscp/facade.test.ts` (parser/wrapper), `safety_number_source.test.ts` (5) |
| Mobile bridge carries the verified sender identity and the D54 verdict | bridge schema v8 (`identityVerdict`, `senderIdentity`, both null outside a bundle-carrying opened receive); stable `FFI_FSCP_IDENTITY_REBIND = -12` on a rebind | `flora_client_native` 95/0 (fcs2), `flora_client_ffi` 67/0 (fcs2, incl. real A2-wire rebind), mobile vitest 1620/0 + FFI module 137/0 |

Frozen decisions of this slice:

- Anchors are resolved after envelope verification through a source keyed by `(senderUserUuid,
  keyEpochId)`; there is no second wire verification.
- A bundle-less wire keeps the identity check off: `fscp_v2.md` §6.5 binds the check to a non-null
  `senderDeviceKeyBundle`, and the established session already authenticates the message.
- `FirstContact` cannot overwrite an anchor by construction: the kernel returns it only when both
the cached and the registry identity are absent.
- Web anchors survive logout by design (owner-sealed payload, TOFU continuity); process-local
  warning queues die with the process.
- Rebind is an error on every layer: web code 11, FFI completion code −12, mobile outcome
  `rebind`; no plaintext, no stored record and no typed result event.

Not covered here: a client-side registry anchor source (the receive path has no device-registry
client; the server validates the registry on send), native anchor persistence (native sessions
are process-local too), and mobile native UI (`P7-4b`). The live-browser smoke of the warning
banner and safety-number modal, previously listed here, is covered by the 2026-12-11 run below.
- **Covered by the 2026-12-11 browser run:** first-contact banner and «Проверить код» → safety
  number in a live two-account DM (16 groups × 8 hex = 128 hex, identical on both sides),
  dedupe after a second message (banner count stayed 1), durable anchors across reload (messages
  still decrypt, safety number still resolves; the process-local warning queue is gone), and an
  empty/whitespace compose no-op. Screenshots: `local/e2e_136_bob_first_contact.png`,
  `local/e2e_136_bob_safety_number.png`, `local/e2e_136_alice_safety_number.png` (machine-local).
- **Wave-136 finding, fixed in wave 137:** when the chat-list preview decrypted a sender's wire
  before the thread was opened, the old preview called the persisting checked receive, wrote the
  TOFU anchor and consumed replay; the later pinned thread read then returned `Stored` with
  `identity: null`, so no `firstContact` banner appeared for that peer. The safety-number modal
  still resolved a number in that state, but the number is parsed from the decrypted wire's
  identity — it was **not** evidence of an anchor (the earlier wording overstated it). Wave 137
  replaced the preview path with the non-persisting `receive_dm_preview`: a realm-local state
  snapshot runs the same checked receive and is discarded, so the base store keeps no anchor,
  replay row or session advance and the rendered thread read stays fresh.
- **Wave-137 browser acceptance (2026-12-11):** with a fresh receiver (Frank) and sender (Dave),
  the chat-list preview decrypted both prekey messages before the thread was ever opened; opening
  the thread then showed «Ключ шифрования E2E Dave получен впервые…» and both messages opened (the
  fix target). Safety numbers were identical on both sides: `755d5328 2a951192 dffcea59 f7c8434c
  02656cc4 a08da382 f4a86a66 0fc64ea6 d650e3ef 0c3b308f 7a968cf7 fa10f944 b8067112 6e411799
  46891258 d8915cc2` (16 × 8 hex). After the thread persisted a session, a reload + preview of a
  third message still decrypted in the list. Not re-observed in this run: live delivery into an
  already-open thread (needed a reload, so the dedupe count after a fresh inbound message was not
  re-measured; the wave-136 run and the unit tests remain that evidence), and the sender's own
  banner for a bundle-less reply (D54 warns on bundle-carrying checked receives only).
- **Still not covered:** a browser rebind (no UI/API lever to publish a different
  `accountIdentity` for the same `(senderUserUuid, keyEpochId)`; the Rust/FFI tests of waves
  128/135 remain the coverage), groups (no DM-banner check in a group thread), and mobile UI
  (`P7-4b`).
- `FCS2-5a`, `FCS2-5b`, `FCS2-G1`/`G2` stay open.
