# FCS2-5b evidence – mobile lane: native facade, mobile v2 path, contract tests, platform gates

Status: evidence recorded 2026-12-09 on the working tree HEAD `c588746d` (`109`) plus the
uncommitted wave 110 changes. Scope: the `5b-evidence` substep of `FCS2-5b`, which the plan
defines as budgets and E2E evidence for the mobile/native lane.
**This record is partial: implementation evidence is green on the current tree; E2E, budget and
device evidence are blocked by the environment and by ADR-27. `FCS2-5b` is not closed.**
Every figure below comes from the execution log ([`implementation_plan.md`](implementation_plan.md),
waves 32–110) or from a command output reproduced in §4; no pass is inferred.

Wave numbers are the log headings. Identifiers keep their English spelling. "Mobile" means
`apps/mobile`; "native" means `products/flora_client/crates/flora_client_native`.

## 1. Scope

`FCS2-5b` has three substeps in plan §10A.1, each with its own exit:

| Substep | Contents | Exit | State on this tree |
| --- | --- | --- | --- |
| `5b-native` | FFI and native facade: process-local stores, vault ports, directed sessions, send/receive orchestration, device material, bridge schema v4–v7, FFI commands/events, safety number, retry policy, approval signing, bootstrap vault | FFI cross-build | Android half passed (wave 98); iOS half blocked (needs macOS/Xcode) |
| `5b-mobile` | Mobile path: bridge typing, correlated command layer, host facade, HTTP adapters, portable choreographers, device lifecycle, text send with exact-wire retry, receive and preview, safety number/state, screen wiring | exact-string, storage and safety tests | green: typecheck and the full mobile suite (1617 tests, including the lane suites) on this tree (§4) |
| `5b-evidence` | Budgets and E2E evidence | budgets + E2E evidence | partial: this document; E2E and budget evidence are blocked (§5) |

In scope:

- delivered implementation and test evidence of the mobile lane (waves 82–110 in detail, the
  foundation of waves 32–78 summarized from the same log);
- the normative mobile points of [`fscp_v2.md`](../security/fscp_v2.md): §6.3 self-copy and local
  body key, §9 safety number, §14 native-only preview, §17 vectors, as far as they constrain the
  delivered slices;
- the gates re-run for this record (§4).

Out of scope:

- `FCS2-5a` (server/web lane) and its wasm budgets; `FCS2-4a` media; `FCS2-4c` organizer and
  franking; group v2 (D17, post-G2); franking v2 (D68);
- the `fscpnp2:` push preview of §14. The native push-preview path stays outside the delivered
  slices; mobile delivers an in-app list preview derived from the stored wire (§3, row 6);
- bootstrap and key-backup UX, device human gates `P7-4b`/M2, `FCS2-6` consolidated vectors, and
  the `FCS2-7a` v1 removal.

Parallel P4-1b slices and the `FCS2-5a` web slices that share the same waves are not part of this
lane and are not claimed here.

## 2. Delivered slices

### 2.1 `5b-native` (waves 32–98)

Gate results are the log headlines; the full acceptance text is in the waves cited.

| Wave | Slice | Module or artifact | What it does | Gate result (log) |
| --- | --- | --- | --- | --- |
| 32 | 1 | `flora_client_native/src/fscp_v2.rs` | native v2 storage seam: replay, exact-wire outbox, device records, sealed identity; owner-bound, redacted `Debug` | native fcs2 25; fscp fcs2 197; ffi 38 default and fcs2; fmt; clippy 0; validator 79 |
| 33 | 2 | same, `tests/fscp_v2_vaults.rs` | backup/D2D-envelope/rotation vault ports; one-transaction `apply_rotation` | native fcs2 36; fscp fcs2 204; clippy 0; validator 79 |
| 34 | 3a | native session store | persisted directed-session store over §10.1 state | native fcs2 42; default 19 |
| 34 | 3b | `flora_client_fscp::v2` | `send_dm_v2`: per-recipient session advance, one envelope, exact wire in outbox | fscp fcs2 212; default 160 |
| 34 | 3c | same | `receive_dm_v2`: replay/sender gate before verify, epoch guard, stored replay | fscp fcs2 221 |
| 34 | 3d | native `apply_rotation` | drops previous-epoch sessions in the same transaction | native fcs2 45 |
| 35a | 4a | `flora_client_fscp::v2` | outbound/inbound PQXDH establishment; no-overwrite `SessionAlreadyExists` | fscp fcs2 231 |
| 35b | 4b | `flora_client_fscp::v2` | first DM with handshake, then no-handshake follow-up and byte-identical outbox retry | fscp fcs2 238 |
| 36 | 5a | `v2_material.rs` | `FscpV2DeviceMaterialV2`, hybrid signer, pending (device signature) and active bundle | fscp fcs2 250 |
| 36 | 5b | native material vault | idempotent `ensure_device_material`, fail-closed import, owner gate | native fcs2 52 |
| 37 | 5c | `v2_material.rs` | material-driven session establishment without leaking private halves | fscp fcs2 256 |
| 37 | 6 | native facade | owned DTOs and `establish_*`/`send_dm`/`receive_dm` over stores | native fcs2 60 |
| 37 | 7 | bridge schema v4 + FFI | events 10–13, commands 12–16, `COUNT = 13`, payload limit 256 KiB, async jobs | ffi fcs2 46; bridge 21; schema 55; `generate --check` 19 |
| 55 | 8 | native bootstrap vault | `FscpV2BootstrapVault`, pending bootstrap lifecycle | native fcs2 67; default 19 |
| 71a | 4c-1 | kernel first-contact | `answer_inbound_handshake_v2`: verify, establish, replay-safe answer | `v2_first_contact` 6; purity 132 files, 0 |
| 71b | 4c-2 | web/native wiring | first-contact answer on `MissingSession`; the duplicate web helper removed | web facade 16; native sessions 18 |
| 73a | native part | native facade | sender envelope bundle resolved from stored material when a handshake is announced | native fcs2 70; ffi fcs2 47; default 39 |
| 74b | 4b | FFI runtime | event 14 `fscp.v2.bundles`, command 17, `COUNT = 14`, mask `0x3fff` | ffi fcs2 49; native 72 |
| 76b | 6b | FFI runtime | safety number and `sendRetry`: events 15/16, commands 18/19, `COUNT = 16`, mask `0xffff` | ffi fcs2 52; native 74 |
| 77b | 7b | native + FFI | device-approval signer over the exact §3.4 preimage; event 17, command 20, `COUNT = 17` | native fcs2 80; ffi fcs2 55; default 19/39 |
| 98 | platform | `scripts/build_fscp_mobile_android.ps1` | Android cross-build of `fscp-mobile-ffi` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) | pass; 815/614/875 KB |

The native failure mode is closed by design: kernel refusals surface as typed errors, FFI
completion carries the error code, and no event is produced for a refused command (waves 77b,
76b). Private halves and passphrases never enter the bridge (wave 37 acceptance; ADR-27).

### 2.2 `5b-mobile` foundation (waves 69–78)

| Wave | Slice | Artifact | What it does | Gate result (log) |
| --- | --- | --- | --- | --- |
| 69a | 1 | `modules/flora_client_ffi/src/bridge.ts` | bridge v4 typing: kinds 10–13/12–16, 14 DTO mirrors, mask `0x1fff` | module 24/24; full mobile 1199 |
| 70a | 2 | same, `v2.ts` | correlated command layer: one `requestId → Promise`, timeouts, cancel, dispose | module 44/44; full 1199 |
| 73b | 3b | `lib/fscp/v2_host.ts` | §6.2 text plaintext, canonical recipients, per-instance session cache, receive parsing | module 58/58; full 1199 |
| 74c | 4c | bridge + `v2.ts` + `v2_host.ts` | device bundles read: event 14, command 17, blank-owner guard | module 66/66; full 1199 |
| 75a | 5a | `modules/.../v2_enrollment.ts` | pending enrollment: 16 OPK ids, one pending PUT, active bundle never sent | module 78/78; full 1199 |
| 75b | 5b | `lib/fscp/v2_enrollment_api.ts`, `v2_device_identity*.ts` | primary-epoch read, pending-bundle PUT, canonical stored device UUID | full 1234 |
| 76c | 6c | bridge + `v2.ts` + `v2_host.ts` | safety number and send-retry commands; 128-hex and closed-action validators | module 88/88; full 1234 |
| 77c | 7c | bridge + `v2.ts` + `v2_host.ts` | approval signing: event 17, command 20, mask `0x1ffff` | module 95; full 1254 |
| 77d | 7d | `lib/fscp/v2_approve_api.ts` | approve POST with exactly the six `ApproveDeviceV2RequestDto` fields | adapter 20/20; full 1254 |
| 78a | 8a | `modules/.../v2_approve.ts` | approve choreographer: active devices → sign → POST; closed outcomes | module 106; full 1273 |
| 78b | 8b | `lib/fscp/v2_approve_api.ts` | active-devices read used for the `active` check and the 409 resolution | adapter 39/39; full 1273 |

### 2.3 `5b-mobile` main lane (waves 82–110)

| Wave | Artifact | What it does | Gate result (log) |
| --- | --- | --- | --- |
| 82a | `lib/fscp/v2_device_host.ts` | one host composition for `enrollDevice`/`approveDevice` with default adapters and injection | 13/13; full 1296 |
| 83a | `modules/.../v2_activation.ts` | activation choreographer: approval read → active bundle validation → PUT; 409 resolved by one devices read | module 118; full 1327 |
| 83b | `lib/fscp/v2_activation_api.ts` | approval GET and active-bundle PUT adapters; strict approval DTO | adapter 31/31; full 1327 |
| 84a | `v2_device_host.ts` | `activateDevice` wired with default activation adapters | 19/19; full 1333 |
| 85a | `lib/fscp/v2_device_linking_core.ts`, `v2_device_linking.ts` | app-level linking: 1 signed + 16 OPK UUIDv4 ids, 17 distinct, blank/duplicate refused before the host | 19/19; full 1352 |
| 86a | `v2_device_lifecycle.test.ts` | full lifecycle on a stateful fake server: pending → not-approved → approved → active → idempotent retry | 6/6; full 1358 |
| 87a | `modules/.../v2_send_recipients.ts` | recipient prep: one lease per device, lease-owner/expiry/pre-key and bundle identity checks | module 132; full 1390 |
| 87b | `lib/fscp/v2_prekey_lease_api.ts` | pre-key lease POST with exactly four fields and strict response parsing | adapter 32/32; full 1390 |
| 88a | `lib/fscp/v2_send_text.ts` | one-call text send: own bundle and device checks, peer prepare, self-copy prepare, one `host.sendText` | 13/13; full 1403 |
| 89a | `lib/fscp/v2_send_flow.ts` | upload loop: kernel `sendRetry` verdict, exact-wire transport retry, rebuild with a fresh `messageUuid`, `sent`/`pending`/`rejected` | 18/18; full 1421 |
| 92b | `lib/fscp/v2_send_upload.ts` | message upload: exact path, five-key body, both halves equal, no push previews | 14/14; full 1435 |
| 93b | `lib/fscp/v2_send_message.ts` | one entry point joining sender, lazy uploader and flow | 7/7; full 1442 |
| 94b | `lib/fscp/v2_receive.ts` | UI-safe receive verdict with the single decrypt-failure text | 9/9; full 1451 |
| 96b | `lib/fscp/v2_safety_number.ts` | safety number derivation and `new`/`unchanged`/`changed` transition with verified reset | 12/12; full 1463 |
| 99a | `lib/fscp/v2_runtime.ts`, `v2_runtime_expo.ts` | process-wide lazy handshake/host, `available()` without start, `forgetSessions`, active-device reader | 14/14; full 1502 |
| 99b | `lib/fscp/v2_dm_send.ts` | DM intent → send result → UI outcome; `unsupported` is the legacy signal | 12/12; full 1502 |
| 99c | `lib/fscp/v2_wire.ts` (local, later a re-export) | `fscp2:` guard; failed row for v2 wire; group path refuses v2 before v1 parsing | 8/8; group crypto 5/5; full 1502 |
| 99d | `app/(tabs)/messages/[conversationUuid].tsx` | v2 text dispatch in the DM screen with legacy fallback and rollback rules | typecheck; full 1502; device check: dispatch ran, returned `unsupported` (wave 100) |
| 101a | `lib/fscp/v2_wire.ts` | sender facts decoded from the exact wire | 19/19 |
| 101b | `lib/use_thread_message_decrypt.ts` | optional v2 receive seam in warm and wave paths | 5/5 |
| 101c | `lib/fscp/v2_thread_receive.ts` | row → wire → facts → request → normalized plaintext, `null` on any failure | 9/9; full 1527 |
| 102a | `lib/fscp/v2_sender_facts.ts` | registry-backed sender facts: owner short-circuit, TTL cache, in-flight dedupe, fail-open | 14/14; full 1527 |
| 102b | `chat_threads_prefetch.ts`, `chat_open_layout_warm.ts` | v2 receive seam in background warm paths | typecheck; full 1527 |
| 103 | `v2_thread_receive.ts`, screen | sender facts seam; resolver called after wire/facts/host, fail-open on throw | 13/13; full 1545 |
| 104a | `[conversationUuid].tsx` | v2 text attempt before v1 `canSend`/`material` gates; explicit fallback rules | typecheck; full 1559 |
| 104b | `lib/fscp/v2_safety_state.ts` | per-owner/per-conversation verified state store, strict load, canonical save | 14/14 |
| 104c | `v2_runtime.ts`, screen | `available()` without lifecycle start; composer enabled for a v2-only environment | runtime 17/17; full 1562 |
| 105a | `products/fscp/ts/src/wire_v2.ts` | `fscp2:` wire facts moved to the TS SoT; mobile module becomes a re-export | SoT 286/286; mobile `v2_wire` 19/19; purity 0 |
| 106a | `lib/fscp/decrypt_text.ts` + two components | one canonical decrypt text; legacy bracket label removed from bubble and list row | 12/12 targeted; full 1565 |
| 107a | `lib/fscp/v2_wire_receive.ts`, `v2_preview.ts`, preview hook, list screen | wire-level receive and one-line list preview; v2 wire bypasses v1 preview gates | preview 10/10; thread 13/13; full 1606 |
| 107b | `lib/fscp/v2_own_plaintext.ts`, `v2_own_receive.ts`, `v2_send_flow.ts`, screen | own-plaintext process-local cache, own-row read without the host, record on `sent` | own 13/13; own receive 8/8; full 1606 |
| 108a | `stores/session_store.ts` | `clearV2OwnPlaintexts()` on the `anonymous` transition | full 1609 |
| 108b | `lib/fscp/v2_preview.ts` | own row answered from the cache before the host path | preview 13/13; full 1609 |
| 109a | `lib/fscp/v2_safety_state_storage.ts` | MMKV adapter for the safety-state port | 4/4; full 1613 |
| 110a | `v2_safety_state.ts`, `v2_safety_state_storage.ts`, `session_store.ts` | exported key prefix and `clearV2SafetyStates()` on the `anonymous` transition | safety state + storage 22/22; full 1617 |

Mobile totals grew monotonically with additive tests: 1199 at 69a, 1234 at 75b, 1273 at 78b,
1296 at 82a, 1327 at 83a, 1358 at 86a, 1421 at 89a, 1463 at 96b, 1502 at 99a, 1545 at 103,
1565 at 106a, 1617 at 110a (141 files). The current run reproduces 1617/1617 (§4).

## 3. Contract evidence

Counts below are from the targeted runs in §4; the wave attribution is in §2.

| Contract point | Implementation | Executed evidence |
| --- | --- | --- |
| v2-only send | [`v2_send_text.ts`](../../apps/mobile/lib/fscp/v2_send_text.ts) builds one `fscp2:` wire through `FscpV2Host.sendText`; [`v2_send_message.ts`](../../apps/mobile/lib/fscp/v2_send_message.ts) joins sender, uploader and flow. No v1 wire builder is called. | `v2_send_text` 13/13; `v2_send_message` 7/7; `v2_send_flow` 23/23. Server with `--features fcs2` accepts only `fscp2:`; a legacy wire is `400 messaging.e2e.wire.unsupported_suite` (waves 98/100). |
| v2-only receive | [`v2_receive.ts`](../../apps/mobile/lib/fscp/v2_receive.ts) maps the host verdict; [`v2_wire_receive.ts`](../../apps/mobile/lib/fscp/v2_wire_receive.ts) gates `fscp2:` and decodes sender facts; [`v2_thread_receive.ts`](../../apps/mobile/lib/fscp/v2_thread_receive.ts) adapts stored rows. | `v2_receive` 9/9; `v2_thread_receive` 13/13; `v2_wire_receive` is covered through those two suites (wave 107a decision). |
| `fscp2:` never enters the v1 parser | [`v2_wire.ts`](../../apps/mobile/lib/fscp/v2_wire.ts) re-exports the TS SoT [`wire_v2.ts`](../../products/fscp/ts/src/wire_v2.ts); the hook writes a failed row for v2 wire; `group_thread_crypto` throws before v1 helpers. | `v2_wire` 19/19; `group_thread_crypto` 5/5; `use_thread_message_decrypt_v2` 5/5. |
| Exact-wire retry | [`v2_send_flow.ts`](../../apps/mobile/lib/fscp/v2_send_flow.ts): `SEND_V2_MAX_TRANSPORT_RETRIES = 2`, `SEND_V2_MAX_REBUILDS = 2`; the kernel `sendRetry` verdict is the only decision; a `sendRetry` throw propagates. | `v2_send_flow` 23/23: exact persisted wire resend, pending on budget exhaustion, rebuild under a fresh `messageUuid`, `unsupported_suite` clears the stored record like an ack and rejects for the caller's v1 fallback, throw not converted to a verdict. |
| Self-copy (§6.3) | `v2_send_text.ts` prepares other active own devices in a second `prepare`; the local device is not a recipient of its own non-self DM; a self-DM prepares the owner once with every own device, the local one included. | `v2_send_text` 13/13; `v2_device_lifecycle` 6/6 checks the exact 10-call HTTP and 5-call FFI sequence. |
| Own-plaintext local read (§6.3) | [`v2_own_plaintext.ts`](../../apps/mobile/lib/fscp/v2_own_plaintext.ts): process-local, 256 records per owner, 96-character wire prefix, prune by `(createdAt, messageUuid)`; [`v2_own_receive.ts`](../../apps/mobile/lib/fscp/v2_own_receive.ts) answers an own row without the host; `v2_send_flow` records only on `sent`. | `v2_own_plaintext` 13/13; `v2_own_receive` 8/8; `v2_send_flow` 23/23 (own-cache cases); `v2_preview` 13/13. |
| Preview mapping | [`v2_preview.ts`](../../apps/mobile/lib/fscp/v2_preview.ts) returns the first non-blank text block of the opened plaintext and `null` for every other case; own wire is answered from the local cache. | `v2_preview` 13/13; preview hook 10/10. This is the in-app list preview, not the §14 `fscpnp2:` push preview. |
| Safety number (§9) | [`v2_safety_number.ts`](../../apps/mobile/lib/fscp/v2_safety_number.ts): one host call, 128 lowercase hex, unordered identity-pair compare, `new`/`unchanged`/`changed`, verified kept only on `unchanged`, key-change warning only on an identity change. | `v2_safety_number` 12/12, including swapped participants, epoch change, rotated key and number-only change. |
| Safety state and session end | [`v2_safety_state.ts`](../../apps/mobile/lib/fscp/v2_safety_state.ts): prefix `fscp.v2.safety.v1.`, one record per owner and conversation, fail-closed load. [`v2_safety_state_storage.ts`](../../apps/mobile/lib/fscp/v2_safety_state_storage.ts): MMKV adapter and `clearV2SafetyStates()`. `session_store.ts` calls both cleanups in the `anonymous` branch. | `v2_safety_state` 15/15; `v2_safety_state_storage` 7/7; wave 110a added 4 cases. |
| Exact decrypt text | [`decrypt_text.ts`](../../apps/mobile/lib/fscp/decrypt_text.ts) exports `FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать"`; `v2_receive.ts` aliases it and maps `rejected`, throw and unknown outcome to it; wave 106a replaced the legacy `[ не удалось расшифровать ]` in the bubble and the list row. | `decrypt_text` 3/3; `v2_receive` 9/9 (exact string, no em dash, brackets or period, no leakage of the rejection). |
| Device lifecycle | `v2_device_host.ts`, `v2_device_linking_core.ts`, `v2_device_lifecycle.test.ts`: enroll → pending, approve → approval record, activate → the active bundle verbatim, 409 resolved by one devices read. | `v2_device_host` 19/19; `v2_device_linking_core` 19/19; `v2_device_lifecycle` 6/6. |
| Runtime | `v2_runtime.ts`: one handshake and one host per process, retry after a failed start, `available()` without start, `forgetSessions`. | `v2_runtime` 17/17. The Expo binding (`v2_runtime_expo.ts`) is not imported by tests. |
| UI wiring | `v2_dm_send.ts` and the DM screen: v2 text attempt before v1 gates when a host is live; `unsupported` rolls back to legacy, `unsupported_suite` continues legacy without rollback, any other rejection or throw rolls back and alerts. The receive seam and the own-receive wrapper are built in one `useMemo`. | `v2_dm_send` 12/12; screen changes are typecheck-covered; the device run executed the dispatch and returned `unsupported` (wave 100). |
| Sender facts | `v2_sender_facts.ts`: owner short-circuit, one registry read per TTL, in-flight dedupe, fail-open solid facts. Used for incoming thread open only; own and self-DM rows make no network call. | `v2_sender_facts` 14/14; `v2_thread_receive` 13/13. |

No test was deleted or weakened. The log records additive test diffs; the only existing-assert
changes are contract boundary shifts (event/command kinds and masks in waves 69a–77c) and one
version 2 → 3 case in the native persist test at wave 55, where version 2 became valid. Group and
v1 paths are unchanged; group v2 is out of scope (D17).

## 4. Gates run now

Environment: Windows, `sh`, Node `v20.19.4`, npm `10.2.3`, HEAD `c588746d`.

### 4.1 Required commands

`cd apps/mobile && npm run typecheck` – exit 0, no diagnostics:

```text
> @flora/mobile@0.15.0-alpha typecheck
> tsc --noEmit
```

`cd apps/mobile && npm run test` – pass; exact summary:

```text
 Test Files  141 passed (141)
      Tests  1617 passed (1617)
   Start at  18:24:32
   Duration  3.56s (transform 5.64s, setup 0ms, collect 23.67s, tests 2.57s, environment 28ms, prepare 14.71s)
```

`node tools/check_path_names.mjs` – pass (count includes this file):

```text
path-names: ok (3523 paths; baseline 0)
```

`node tools/doc_lint.mjs` – pass after this file was added:

```text
doc-lint: 153 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations
```

### 4.2 Additional targeted runs

These runs back §3 and are not part of the required four.

`cd apps/mobile && npx vitest run --config modules/flora_client_ffi/vitest.config.ts`:

```text
 Test Files  7 passed (7)
      Tests  132 passed (132)
```

`cd apps/mobile && npx vitest run lib/fscp`:

```text
 Test Files  25 passed (25)
      Tests  393 passed (393)
```

`cd apps/mobile && npx vitest run lib/fscp/v2_safety_number.test.ts lib/fscp/v2_safety_state.test.ts lib/fscp/v2_safety_state_storage.test.ts lib/fscp/v2_runtime.test.ts lib/fscp/v2_dm_send.test.ts lib/fscp/v2_sender_facts.test.ts lib/fscp/v2_receive.test.ts lib/fscp/v2_own_plaintext.test.ts lib/fscp/v2_device_linking_core.test.ts`:

```text
 Test Files  9 passed (9)
      Tests  118 passed (118)
```

`cd apps/mobile && npx vitest run lib/fscp/v2_device_identity_core.test.ts lib/use_thread_message_decrypt_v2.test.ts lib/group_thread_crypto.test.ts lib/use_messages_list_preview_decrypt.test.ts`:

```text
 Test Files  4 passed (4)
      Tests  34 passed (34)
```

### 4.3 Not run here

Rust workspace gates (`fmt`, `clippy`, `cargo test`, `cargo deny`, architecture validator), the
bridge schema generator and `generate --check`, device or emulator suites, PostgreSQL suites and
browser E2E were not run for this record. Their last recorded results are in the log (waves
97/98), in [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md) §6 and in
[`p7_4b_device_evidence.md`](p7_4b_device_evidence.md); those results are cited, not re-measured.

## 5. Platform and evidence status

| Item | Status | Basis |
| --- | --- | --- |
| Android FFI cross-build | pass | wave 98: `cargo-ndk 4.1.2`, NDK `27.1.12297006`, [`build_fscp_mobile_android.ps1`](../../scripts/build_fscp_mobile_android.ps1); `arm64-v8a` 815 KB, `armeabi-v7a` 614 KB, `x86_64` 875 KB |
| iOS FFI cross-build | blocked | needs macOS/Xcode; `scripts/build_fscp_mobile_ios.sh` cannot run here (readiness §4/§6) |
| Device send/receive E2E | blocked by ADR-27 | `POST epochs` is web-only (`5b-native` boundary, variant C). Mobile can enroll a pending device; approval is signed by an active device; publishing the active bundle on mobile needs account-identity import, which is post-G2 or a separate ADR. On a single phone with no web bootstrap and no second active device there is no v2 material. The DB in the device run had 0 rows in all v2 tables; the wave 100 dispatch returned `unsupported` and fell back to legacy, where the `fcs2` server rejected the legacy wire with `400 messaging.e2e.wire.unsupported_suite` |
| Device human gates | partial | wave 98: app launch, crash-free, IME, TalkBack bind and accessible names verified; actual TTS announcements and FCS-2 send/receive/media not closed. `P7-4b`/M2 are not closed |
| PostgreSQL suites | environment-gated | wave 98 on local PG 17.9: `fscp_v2_pg` 6/8 (two pre-existing red: Windows 100-ns timestamp precision and the idempotency assertion), `organizer_v2_routes_pg` 2/2; legacy `device_registry_pg` 0/4 and `franking_reports_pg` 2/7, both failing on the missing v1 table. Not re-run here |
| Browser E2E | not performed | web v2 thread pins are covered by node:test (wave 105b); the chat-level browser journey is open (5a residual) |
| Mobile FFI budget | blocked | the log and the plan define no numeric mobile FFI budget. The only measured figures are the Android release `.so` sizes above; the dev-run PSS about 807 MB and the dev APK 208/140 MB are informational and are not a release budget |
| CI greenness at HEAD | unconfirmed | wave 98: `c9fbb650` has no CI run; the last runs on other commits are `failure`. The current tree also carries uncommitted waves 109–110 |

Wave 98's Android pass closes the Android half of the `5b-native` exit. The iOS half and the E2E
half of `5b-evidence` stay open.

## 6. Residual and open

**`5b-evidence` is partial: implementation evidence is green, E2E/budget/device evidence is
blocked, therefore `FCS2-5b` is not closed.** The remaining items:

1. **Phone-only v2 material is impossible under ADR-27.** With no web bootstrap and no second
   active device, the phone cannot create the v2 epoch or publish an active bundle. Device
   send/receive waits for a web bootstrap or an ADR decision on a mobile active bundle; approval
   and enrollment themselves are not blocked.
2. **Own-v2 plaintext is process-local.** The cache lives in memory, is cleared on the
   `anonymous` transition and holds at most 256 records per owner. A cold start depends on the
   decrypt-warm disk cache; without it the list may show a placeholder and the thread may show
   the failure label. No persistent own-plaintext store exists in native.
3. **Safety UI is not wired.** `v2_safety_number`, `v2_safety_state` and the MMKV adapter have no
   screen or component consumer; the session-end clear exists but runs invisibly. Expo screens are
   frozen until W9d, and the native P7 lane was stopped by the user decision of 2026-12-09.
4. **`FCS2-6` consolidated vectors are open.** The lane has per-slice suites (§3) but not the
   consolidated §17 vector set; `FCS2-5a`, `FCS2-5b`, `FCS2-G1`, `FCS2-G2` and `P7-4b` stay open.
5. **Device lifecycle has no caller.** `createV2DeviceHost`, `createStoredV2DeviceLinking` and
   `activateDevice` are tested but no screen or store calls them.
6. **Media v2 is not wired.** The media path still goes legacy and is blocked by the same
   `unsupported_suite` 400; `FCS2-4a` owns the media surface.
7. **Push preview (§14) is not implemented.** The mobile preview is an in-app list preview from
   the stored wire. The `fscpnp2:` path, its keys and its client verification remain outside this
   lane; native preview-key material has only the native unit coverage recorded at wave 36.
8. **Sender facts use solid defaults when the registry seam is absent or throws** for incoming
   thread open; the server checked the wire at acceptance. The registry resolver is wired on the
   thread and preview paths, not on own/self-DM rows.
9. **Durable native storage and sealing stay host glue.** The native stores are process-local;
   the D2D recovery vault port was deliberately not implemented in the process-local seam
   (`D-5b-native-1`), and the existing backup/rotation vault ports still need the OS keystore
   adapter for durable storage and sealing.
10. **iOS cross-build is blocked by the environment** (macOS/Xcode), so the `5b-native` exit is
    only half proven.
11. **CI greenness at HEAD is unconfirmed**, and the current tree carries uncommitted waves 109–110.
12. **The pre-existing `cargo deny` advisory** recorded in wave 97 (`RUSTSEC-2026-0620` class,
    `curve25519-dalek` via `ed25519-dalek`) is unrelated to this lane and still needs a separate
    breaking-upgrade decision.

## 7. Files map

| Area | Files |
| --- | --- |
| Native Rust | [`flora_client_native/src/fscp_v2.rs`](../../products/flora_client/crates/flora_client_native/src/fscp_v2.rs), `tests/fscp_v2_stores.rs`, `tests/fscp_v2_vaults.rs`, `tests/fscp_v2_sessions.rs`, `tests/fscp_v2_material.rs`, `tests/fscp_v2_approve.rs`; [`flora_client_fscp/src/v2.rs`](../../products/flora_client/crates/flora_client_fscp/src/v2.rs), `src/v2_material.rs` |
| FFI and bridge (Rust) | `flora_client_ffi/src/{abi,runtime,async_engine,fscp_v2_jobs}.rs`, [`include/flora_client_ffi.h`](../../products/flora_client/crates/flora_client_ffi/include/flora_client_ffi.h); [`artifacts/contracts/bridge/bridge.schema.json`](../../artifacts/contracts/bridge/bridge.schema.json), `fixtures/**`, `flora_client_bridge_contracts/src/generated/bridge.rs` |
| Bridge and portable TS | [`modules/flora_client_ffi/src/bridge.ts`](../../apps/mobile/modules/flora_client_ffi/src/bridge.ts), [`v2.ts`](../../apps/mobile/modules/flora_client_ffi/src/v2.ts), `v2_host.ts`, `v2_enrollment.ts`, `v2_approve.ts`, `v2_activation.ts`, `v2_send_recipients.ts`, `index.ts` |
| Mobile HTTP adapters | `lib/fscp/v2_enrollment_api.ts`, `v2_approve_api.ts`, `v2_activation_api.ts`, `v2_prekey_lease_api.ts`, `v2_device_identity_core.ts`, `v2_device_identity.ts` |
| Mobile composition | `lib/fscp/v2_device_host.ts`, `v2_device_linking_core.ts`, `v2_device_linking.ts`, `v2_send_text.ts`, `v2_send_flow.ts`, `v2_send_upload.ts`, `v2_send_message.ts`, `v2_dm_send.ts`, `v2_receive.ts`, `v2_wire_receive.ts`, `v2_thread_receive.ts`, `v2_preview.ts`, `v2_own_plaintext.ts`, `v2_own_receive.ts`, `v2_sender_facts.ts`, `v2_runtime.ts`, `v2_runtime_expo.ts` |
| Wire helpers and text | `lib/fscp/v2_wire.ts`, `lib/fscp/decrypt_text.ts`; TS SoT [`products/fscp/ts/src/wire_v2.ts`](../../products/fscp/ts/src/wire_v2.ts) |
| Safety | `lib/fscp/v2_safety_number.ts`, `lib/fscp/v2_safety_state.ts`, `lib/fscp/v2_safety_state_storage.ts` |
| Hooks, screens, stores | `lib/use_thread_message_decrypt.ts`, `lib/use_messages_list_preview_decrypt.ts`, `lib/chat_threads_prefetch.ts`, `lib/chat_open_layout_warm.ts`, `lib/group_thread_crypto.ts`; `app/(tabs)/messages/index.tsx`, `app/(tabs)/messages/[conversationUuid].tsx`; `components/chat_message_bubble.tsx`, `components/conversation_list_row.tsx`; [`stores/session_store.ts`](../../apps/mobile/stores/session_store.ts) |
| Normative and plan docs | [`fscp_v2.md`](../security/fscp_v2.md) §6.3/§9/§14/§17; [`ADR-27`](../adr/adr_27_fcs2_mobile_bootstrap_secret_boundary.md); [`implementation_plan.md`](implementation_plan.md) waves 32–110; [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md); [`p7_4b_device_evidence.md`](p7_4b_device_evidence.md); [`fcs2_5a_evidence.md`](fcs2_5a_evidence.md) |
