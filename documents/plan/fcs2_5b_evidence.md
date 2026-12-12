# FCS2-5b evidence – mobile lane: native facade, mobile v2 path, contract tests, platform gates

Status: evidence recorded 2026-12-09 on the working tree HEAD `c588746d` (`109`) plus the
uncommitted wave 110 changes; refreshed 2026-12-11 against HEAD `e3b3f3cc` (`137`), with waves
123–137 committed and wave 138 accepted; refreshed 2026-12-12 on HEAD `0ef222d4` (`1`) with the
uncommitted waves 142–143. Scope: the `5b-evidence` substep of `FCS2-5b`, which the
plan defines as budgets and E2E evidence for the mobile/native lane. Wave 138 delivered the
mobile safety-number service composition (138a) and this evidence refresh (138b); waves 142–143
mounted the identity-warning and safety-number UI in the DM screen and fixed the `fcs2` FFI build
scripts (§9).
**This record is partial: implementation evidence is green; E2E, budget, iOS and device evidence
are blocked by the environment and by ADR-27. `FCS2-5b` is not closed.**
Every figure below comes from the execution log ([`implementation_plan.md`](implementation_plan.md),
waves 32–137) or from a command output reproduced in §4; no pass is inferred.

Wave numbers are the log headings. Identifiers keep their English spelling. "Mobile" means
`apps/mobile`; "native" means `products/flora_client/crates/flora_client_native`.

## 1. Scope

`FCS2-5b` has three substeps in plan §10A.1, each with its own exit:

| Substep | Contents | Exit | State on this tree |
| --- | --- | --- | --- |
| `5b-native` | FFI and native facade: process-local stores, vault ports, directed sessions, send/receive orchestration, device material, bridge schema v4–v8 (typing 69a; v5 74a; v6 76a; v7 77a; v8 134a), FFI commands/events, safety number, retry policy, approval signing, bootstrap vault; device lifecycle chain 82–86 (enrollment/approval/activation plus the integration test), sender-bundle resolution (73a), safetyNumber/sendRetry runtime (76b), device approval signing (77b), checked receive with identity anchors (130b), stable rebind code `FFI_FSCP_IDENTITY_REBIND = -12` (135a), non-persisting preview receive event 18/command 21 (142a) | FFI cross-build | Android half passed (wave 98, 2026-12-09); iOS half blocked (needs macOS/Xcode) |
| `5b-mobile` | Mobile path: bridge typing (69a), correlated command layer (70a), host facade (73b), HTTP adapters, portable choreographers, device lifecycle (82–86), text send with exact-wire retry (89a), v2 runtime host (99a), DM send adapter (99b), wire guard (99c), screen send wiring with legacy fallback (99d/104a/104c), receive seam and registry sender facts (101b/101c/102a/103), own-plaintext session cache (107b), incoming list preview and seam (107a/108b), canonical decrypt text (106a), safety-number layer/state store/MMKV adapter/session-end clear (96b/104b/109a/110a), bridge receive verdict types v8 (134b), typed rebind outcome (135a), portable identity readers (133b), safety-number service composition (138a), non-persisting list preview (142b), identity sink and warning queue (142c), safety-number UI logic (142d), DM-screen identity-warning and safety-number wiring (143a/143c), `--features fcs2` in the `flora_client_ffi` build scripts (143d) | exact-string, storage and safety tests | green: typecheck and full mobile suite 1713/1713 (147 files) at wave 143 acceptance; FFI-module suite 137/137 at wave 135; the identity-warning banner and the safety-number modal are mounted in the DM screen (§9); device evidence is still missing |
| `5b-evidence` | Budgets and E2E evidence | budgets + E2E evidence | partial: this document; latest recorded gates are mobile 1713/1713 (147 files), FFI-module 137/137, apps/web 497/497 and the Rust crate suites in §4.2; E2E, budget, iOS and device evidence are blocked (§5) |

In scope:

- delivered implementation and test evidence of the mobile lane (waves 82–110 and 128–137 in detail, the
  foundation of waves 32–78 summarized from the same log);
- the normative mobile points of [`fscp_v2.md`](../security/fscp_v2.md): §6.3 self-copy and local
  body key, §6.5 sender-identity check on a bundle-carrying receive, §9 safety number, §14
  native-only preview, §17 vectors, as far as they constrain the delivered slices;
- the gates recorded or re-run for this record (§4).

Out of scope:

- `FCS2-5a` (server/web lane) and its wasm budgets; `FCS2-4a` media; `FCS2-4c` organizer and
  franking; group v2 (D17, post-G2); franking v2 (D68);
- the `fscpnp2:` push preview of §14. The native push-preview path stays outside the delivered
  slices; mobile delivers an in-app list preview derived from the stored wire (§3, Preview mapping).
- bootstrap and key-backup UX, device human gates `P7-4b`/M2, `FCS2-6` consolidated vectors, and
  the `FCS2-7a` v1 removal.

Parallel P4-1b slices and the `FCS2-5a` web slices that share the same waves are not part of this
lane and are not claimed here.

## 2. Delivered slices

### 2.1 `5b-native` (waves 32–98, 128–135)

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
| 98 | platform | `scripts/build_fscp_mobile_android.ps1` | Android cross-build of `fscp-mobile-ffi` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) | pass (2026-12-09); 815/614/875 KB |
| 128c | native anchors | `flora_client_native/src/fscp_v2.rs` | process-local `identity_anchors` map keyed by `(senderUserUuid, keyEpochId)` with cached/record/clear methods; a poisoned lock is a cache miss, not a panic | native fcs2 85/0 (+5), default 19/0 |
| 130b | checked native receive | `fscp_v2.rs` | `receive_dm` runs `receive_dm_checked_v2` over a private snapshot of the anchors, records the anchor only after a fresh `Opened`, and exposes `NativeV2SessionError::SenderIdentityRebind`; FFI/bridge unchanged | native fcs2 90/0 (+5), default 19/0 |
| 134a | bridge schema v8 | schema, generated bridge, native and FFI | `identityVerdict` (`bound` or `firstContact`) and `senderIdentity` on `FscpV2ReceivedDto`, both null outside a bundle-carrying `opened`; `BRIDGE_SCHEMA_VERSION = 8`; a rebind is a protocol failure, not a value | native fcs2 95/0 (+5); ffi fcs2 63/0; contracts-schema 55/0; `generate --check` 19; `check` 11 schemas |
| 135a | stable rebind code | `abi.rs`, `async_engine.rs`, `fscp_v2_jobs.rs` | `FFI_FSCP_IDENTITY_REBIND = -12` with `Completion::FailedCode`; a rebind produces no result event; the generic FSCP failure stays `-11` | ffi fcs2 67/0 (+4), default 41/0 |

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

### 2.3 `5b-mobile` main lane (waves 82–110, 133–135)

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
| 133b | `products/fscp/ts/src/account_identity_v2.ts` | portable identity readers: `V2AccountIdentityPublic`, `readV2WireSenderIdentity`, `readV2DeviceBundleIdentity`; the same strict UUID/base64url/length checks for web and mobile, `null` on any error | products/fscp 302/0 (+16); client-core 665/5 skip; web adapter tests unchanged |
| 134b | `modules/flora_client_ffi/src/{bridge.ts,v2.ts,v2_host.ts}`, `lib/fscp/v2_receive.ts` | schema v8 receive identity: strict nullable `senderIdentity`/`identityVerdict` validators, both fields forwarded for every outcome | mobile 1618/0; FFI-module 136/0 |
| 135a | `modules/flora_client_ffi/src/{bridge.ts,v2.ts}`, `lib/fscp/v2_receive.ts` | `FFI_STATUS.identityRebind = -12` and the typed `{ kind: "rebind" }` outcome; the error text stays out of the UI | mobile 1620/0 (+2); FFI-module 137/0 |

Mobile totals grew monotonically with additive tests: 1199 at 69a, 1234 at 75b, 1273 at 78b,
1296 at 82a, 1327 at 83a, 1358 at 86a, 1421 at 89a, 1463 at 96b, 1502 at 99a, 1545 at 103,
1565 at 106a, 1617 at 110a, 1618 at 134b, 1620 at 135a (141 files). Wave 138 baseline records
1620/1620 (141 files); the suite was not re-run for this 138b document refresh.

## 3. Contract evidence

Counts below are the latest targeted results in §4; the wave attribution is in §2.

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
| Checked receive and identity anchors (D54) | Native `receive_dm` calls `receive_dm_checked_v2` over a private anchor snapshot; the anchor is written only after a fresh `Opened`; replay is decided before anchors; a rebind rejects before session access with no plaintext and no stored record. Web anchors are durable in sealed payload v3; native anchors are process-local. | fscp fcs2 296/0 (wave 128a, 7 checked-receive tests); native fcs2 90/0 (130b, 5 E2E tests); native anchors 85/0 (128c, 5 tests); FFI 67/0 (135a) |
| Receive identity on the bridge (schema v8) | `FscpV2ReceivedDto` carries `identityVerdict` (`bound` or `firstContact`) and `senderIdentity`, both non-null only for a bundle-carrying `opened`; bundle-less, replay and failures keep them null; mobile validates both strictly and forwards them for every outcome. | native fcs2 95/0 (134a); ffi fcs2 63/0; contracts-schema 55/0; `generate --check` 19; mobile 1618/0 and FFI-module 136/0 (134b) |
| Typed rebind outcome | `FFI_FSCP_IDENTITY_REBIND = -12` distinguishes a rebind from the generic `-11` failure; mobile maps `-12` to `{ kind: "rebind" }` and keeps `failed` for other errors; no plaintext or result event crosses the bridge. | ffi fcs2 67/0 and default 41/0 (135a); mobile 1620/0 and FFI-module 137/0 |
| Portable identity readers | `products/fscp/ts/src/account_identity_v2.ts` exports `V2AccountIdentityPublic`, `readV2WireSenderIdentity` and `readV2DeviceBundleIdentity` with the same strict checks for web and mobile; the web module is a thin adapter. | products/fscp 302/0, including 16 reader tests (133b); client-core 665/5 skip; web adapter tests unchanged |

No test was deleted or weakened. The log records additive test diffs; the only existing-assert
changes are contract boundary shifts (event/command kinds and masks in waves 69a–77c), the native
persist version 2 → 3 case at wave 55, the sealed-payload unsupported-version assert 3 → 4 and
`json!(2)` → `json!(3)` at wave 131a (5a boundary), and additive fake-handle updates required by
schema v8 (waves 134b and 137b). Group and v1 paths are unchanged; group v2 is out of scope (D17).

## 4. Gates run now

Environment: Windows, `sh`, Node `v20.19.4`, npm `10.2.3`, HEAD `e3b3f3cc` (`137`). This 138b
document refresh re-ran only the two documentation gates; the mobile, FFI, web and Rust figures
below are the latest results recorded in the execution log, each with its wave.

### 4.1 Required commands

`node tools/check_path_names.mjs` - pass:

```text
path-names: ok (3554 paths; baseline 0)
```

The working tree also carries the two wave-138a service files (untracked until committed), which
account for the +2 paths over the 3552 paths recorded at wave 138 baseline.

`node tools/doc_lint.mjs` - pass:

```text
doc-lint: 157 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations
```

`cd apps/mobile && npm run typecheck` - pass; recorded at wave 138 baseline.

`cd apps/mobile && npm run test` - 1620 passed in 141 files; recorded at wave 138 baseline. The
suite was not re-run for this document slice.

### 4.2 Additional targeted runs

These figures back §3 and are the latest log-recorded results; none was re-run for this slice.

| Suite | Result | Wave |
| --- | --- | --- |
| Mobile FFI module (`modules/flora_client_ffi/vitest.config.ts`) | 137/137 | 135a |
| Rust `flora-client-fscp` | 160/0 default, 296/0 `fcs2` | 137 baseline |
| Rust `flora-client-web` (`fscp,fcs2`) | 200/0 | 137a |
| Rust `flora-client-native` | 95/0 `fcs2`, 19/0 default | 134a/135 |
| Rust `flora-client-ffi` | 67/0 `fcs2`, 41/0 default | 135a |
| Rust `flora-contracts-schema` | 55/0 | 134a |
| `products/fscp` | 302/0, including 16 identity-reader tests | 133b |
| `client-core` | 666 pass / 5 skip | 137b |
| `apps/web` | 497/0 | 137b |
| Bridge generator | `generate --check` 19 artifacts; `check` 11 schemas plus fixtures | 134a |
| Purity | 133 files / 0 | 137 |
| `check:chat-fscp` | 71 chat + 274 non-chat / 0 violations; 24/24 self-tests | 137 |

### 4.3 Not run here

The full mobile suite, the Rust workspace gates (`fmt`, `clippy`, `cargo test`, `cargo deny`,
architecture validator), PostgreSQL suites, mobile device/emulator suites and browser E2E for the
mobile lane were not re-run for this 138b document refresh. Their latest recorded results are in
§4.2 and §5: wave 138 baseline for the mobile suite, waves 128–137 for the Rust and web suites,
wave 98 for PostgreSQL and the device run. Browser D54 journeys on the web lane were run in waves
136–137 (§5); a browser rebind remains unreproducible. For the 2026-12-12 refresh, the wave
142–143 mobile and FFI results in §9 are likewise acceptance-recorded, not re-run here.

## 5. Platform and evidence status

| Item | Status | Basis |
| --- | --- | --- |
| Android FFI cross-build | pass | wave 98 (2026-12-09): `cargo-ndk 4.1.2`, NDK `27.1.12297006`, [`build_fscp_mobile_android.ps1`](../../scripts/build_fscp_mobile_android.ps1); `arm64-v8a` 815 KB, `armeabi-v7a` 614 KB, `x86_64` 875 KB |
| iOS FFI cross-build | blocked | needs macOS/Xcode; `scripts/build_fscp_mobile_ios.sh` cannot run here (readiness §4/§6) |
| Bridge schema and FFI surface | green | schema v8 with `BRIDGE_SCHEMA_VERSION = 8`, `identityVerdict`/`senderIdentity` on receive, and `FFI_FSCP_IDENTITY_REBIND = -12`; `generate --check` 19 artifacts, `check` 11 schemas plus fixtures, `COUNT = 17` (waves 134a/135a) |
| Device send/receive E2E | blocked by ADR-27 | `POST epochs` is web-only (`5b-native` boundary, variant C). Mobile can enroll a pending device; approval is signed by an active device; publishing the active bundle on mobile needs account-identity import, which is post-G2 or a separate ADR. On a single phone with no web bootstrap and no second active device there is no v2 material. The DB in the device run had 0 rows in all v2 tables; the wave 100 dispatch returned `unsupported` and fell back to legacy, where the `fcs2` server rejected the legacy wire with `400 messaging.e2e.wire.unsupported_suite` |
| Device human gates | partial | wave 98: app launch, crash-free, IME, TalkBack bind and accessible names verified; actual TTS announcements and FCS-2 send/receive/media not closed. The 2026-12-09 user decision waived only signature components (wave 107); `P7-4b`/M2 are not closed |
| PostgreSQL suites | environment-gated | wave 98 on local PG 17.9: `fscp_v2_pg` 6/8 (two pre-existing red: Windows 100-ns timestamp precision and the idempotency assertion), `organizer_v2_routes_pg` 2/2; legacy `device_registry_pg` 0/4 and `franking_reports_pg` 2/7, both failing on the missing v1 table. Docker/PG were unavailable at wave 138 baseline; the suites were not re-run after wave 98 |
| Browser E2E | partial | the web D54 journey passed on the local stack in waves 136–137: first-contact banner, «Проверить код» → safety number on both sides, dedupe, reload with durable anchors, and the wave 137 non-persisting preview fix ([`fcs2_5a_evidence.md`](fcs2_5a_evidence.md) §7). A browser rebind is not reproducible, groups were not checked, and mobile browser/device E2E was not performed. This is cross-lane evidence; `FCS2-5a` remains open |
| Mobile, FFI and web suites | green | mobile 1713/1713 (147 files) at wave 143 acceptance; FFI-module 137/137 at wave 135; apps/web 497/497 at wave 137; Rust crate counts in §4.2; the mobile UI wiring is in §9 |
| Mobile FFI budget | blocked | the log and the plan define no numeric mobile FFI budget. The only measured figures are the Android release `.so` sizes above; the dev-run PSS about 807 MB and the dev APK 208/140 MB are informational and are not a release budget |
| CI greenness at HEAD | unconfirmed | the log records no CI result for `e3b3f3cc` (`137`); earlier runs on other commits are `failure` (wave 98) |

Wave 98's Android pass closes the Android half of the `5b-native` exit. The iOS half and the E2E
half of `5b-evidence` stay open; the bridge is now at schema v8, but that is implementation
evidence, not an exit. `FCS2-G1` remains open.

## 6. Residual and open

**`5b-evidence` is partial: implementation evidence is green, E2E/budget/device evidence is
blocked, therefore `FCS2-5b` is not closed.** The remaining items:

1. **Mobile safety and identity-warning UI is mounted (waves 142–143), and the `P7-4b`/W9d
   device gate is open.** `V2IdentityWarningBanner`, `V2SafetyNumberModal`, the process-local
   warning queue and the chat-screen safety controller are wired into the DM screen (§9); what is
   missing is device evidence, not UI code. The native P7 lane was stopped by the user decision of
   2026-12-09; that decision waived signature components only, and the evidence components remain
   hard.
2. **Device send/receive is blocked by ADR-27.** With no web bootstrap and no second active
   device, the phone cannot create the v2 epoch or publish an active bundle. The wave 100 device
   dispatch returned `unsupported` and fell back to legacy; approval and enrollment themselves
   are not blocked.
3. **The mobile safety-number service composition (138a) now has a screen consumer (143c).**
   `v2_safety_service.ts` composes the portable identity readers, the derivation layer and the
   safety-state store; the DM screen builds it through `createV2ChatSafetyController` with
   `createV2SafetyStateStorage` and the newest inbound `fscp2:` peer wire (§9). The safety-state
   store and the MMKV adapter are tested and consumed; the session-end clear still runs invisibly,
   and device E2E remains missing.
4. **Native v2 state is process-local.** Sessions, outbox, material, replay and identity anchors
   live in the native process; native anchors are not persisted and have no session-end clear.
   Web anchors are durable in sealed payload v3. The own-plaintext cache is process-local (256
   records per owner, cleared on the `anonymous` transition); a cold start relies on the
   decrypt-warm disk cache, and no persistent own-plaintext store exists in native.
5. **Browser rebind is not reproducible.** No UI/API lever publishes a different
   `accountIdentity` for the same `(senderUserUuid, keyEpochId)`; the Rust/FFI tests of waves 128
   and 135 remain the coverage. Live delivery into an already-open thread was not observed in the
   wave 137 browser run (a reload was needed); the wave 136 run and the unit tests remain that
   evidence.
6. **Groups are v1-only.** Group v2 is out of scope (D17); the group path refuses `fscp2:` before
   v1 parsing, and no group E2E exists.
7. **PostgreSQL suites are environment-gated.** Wave 98 on local PG 17.9: `fscp_v2_pg` 6/8 with
   the two pre-existing reds (Windows 100-ns timestamp precision; the idempotency assertion),
   `organizer_v2_routes_pg` 2/2; legacy `device_registry_pg` 0/4 and `franking_reports_pg` 2/7
   fail on the missing v1 table. Docker/PG were unavailable at wave 138 baseline, so these were
   not re-run after wave 98.
8. **`FCS2-6` consolidated vectors are open.** The lane has per-slice suites (§3) but not the
   consolidated §17 vector set; `FCS2-5a`, `FCS2-5b`, `FCS2-G1`, `FCS2-G2` and `P7-4b` stay open.
9. **Media v2 is not wired.** The media path still goes legacy and is blocked by the same
   `unsupported_suite` 400; `FCS2-4a` owns the media surface.
10. **Push preview (§14) is not implemented.** The mobile preview is an in-app list preview from
    the stored wire. The `fscpnp2:` path, its keys and its client verification remain outside this
    lane; native preview-key material has only the native unit coverage recorded at wave 36.
11. **Sender facts fail open.** The registry resolver returns solid defaults when the registry
    seam is absent or throws, and it is wired on incoming thread open only, not on own/self-DM
    rows.
12. **Durable native storage and sealing stay host glue.** The native stores are process-local;
    the D2D recovery vault port was deliberately not implemented in the process-local seam
    (`D-5b-native-1`), and the existing backup/rotation vault ports still need the OS keystore
    adapter for durable storage and sealing.
13. **iOS cross-build is blocked by the environment** (macOS/Xcode), so the `5b-native` exit is
    only half proven.
14. **CI greenness at HEAD is unconfirmed.** The log records no CI result for `e3b3f3cc` (`137`);
    the last runs on other commits are `failure` (wave 98).
15. **The pre-existing `cargo deny` advisory** recorded in wave 97 (`RUSTSEC-2026-0620` class,
    `curve25519-dalek` via `ed25519-dalek`) is unrelated to this lane and still needs a separate
    breaking-upgrade decision.

## 7. Files map

| Area | Files |
| --- | --- |
| Native Rust | [`flora_client_native/src/fscp_v2.rs`](../../products/flora_client/crates/flora_client_native/src/fscp_v2.rs), `tests/fscp_v2_stores.rs`, `tests/fscp_v2_vaults.rs`, `tests/fscp_v2_sessions.rs`, `tests/fscp_v2_material.rs`, `tests/fscp_v2_approve.rs`, `tests/fscp_v2_identity_anchors.rs`, `tests/fscp_v2_checked_receive.rs`; [`flora_client_fscp/src/v2.rs`](../../products/flora_client/crates/flora_client_fscp/src/v2.rs), `tests/v2_checked_receive.rs`, `src/v2_material.rs` |
| FFI and bridge (Rust) | `flora_client_ffi/src/{abi,runtime,async_engine,fscp_v2_jobs}.rs`, [`include/flora_client_ffi.h`](../../products/flora_client/crates/flora_client_ffi/include/flora_client_ffi.h); schema v8 in [`artifacts/contracts/bridge/bridge.schema.json`](../../artifacts/contracts/bridge/bridge.schema.json), `fixtures/**`, `flora_client_bridge_contracts/src/generated/bridge.rs` |
| Bridge and portable TS | [`modules/flora_client_ffi/src/bridge.ts`](../../apps/mobile/modules/flora_client_ffi/src/bridge.ts), [`v2.ts`](../../apps/mobile/modules/flora_client_ffi/src/v2.ts), `v2_host.ts`, `v2_enrollment.ts`, `v2_approve.ts`, `v2_activation.ts`, `v2_send_recipients.ts`, `index.ts` |
| Mobile HTTP adapters | `lib/fscp/v2_enrollment_api.ts`, `v2_approve_api.ts`, `v2_activation_api.ts`, `v2_prekey_lease_api.ts`, `v2_device_identity_core.ts`, `v2_device_identity.ts` |
| Mobile composition | `lib/fscp/v2_device_host.ts`, `v2_device_linking_core.ts`, `v2_device_linking.ts`, `v2_send_text.ts`, `v2_send_flow.ts`, `v2_send_upload.ts`, `v2_send_message.ts`, `v2_dm_send.ts`, `v2_receive.ts`, `v2_wire_receive.ts`, `v2_thread_receive.ts`, `v2_preview.ts`, `v2_own_plaintext.ts`, `v2_own_receive.ts`, `v2_sender_facts.ts`, `v2_runtime.ts`, `v2_runtime_expo.ts`, `v2_identity_warnings.ts`, `v2_chat_warnings.ts` |
| Wire helpers and text | `lib/fscp/v2_wire.ts`, `lib/fscp/decrypt_text.ts`; TS SoT [`products/fscp/ts/src/wire_v2.ts`](../../products/fscp/ts/src/wire_v2.ts) and portable identity readers [`products/fscp/ts/src/account_identity_v2.ts`](../../products/fscp/ts/src/account_identity_v2.ts) |
| Safety | `lib/fscp/v2_safety_number.ts`, `lib/fscp/v2_safety_state.ts`, `lib/fscp/v2_safety_state_storage.ts`, `lib/fscp/v2_safety_service.ts`, `lib/fscp/v2_safety_ui.ts`, `lib/fscp/v2_chat_safety.ts`; `components/messages/v2_safety_number_modal.tsx` (waves 142d/143a/143c; mounted in the DM screen) |
| Hooks, screens, stores | `lib/use_thread_message_decrypt.ts`, `lib/use_messages_list_preview_decrypt.ts`, `lib/chat_threads_prefetch.ts`, `lib/chat_open_layout_warm.ts`, `lib/group_thread_crypto.ts`; `app/(tabs)/messages/index.tsx`, `app/(tabs)/messages/[conversationUuid].tsx`; `components/chat_message_bubble.tsx`, `components/conversation_list_row.tsx`, `components/messages/v2_identity_warning_banner.tsx`; [`stores/session_store.ts`](../../apps/mobile/stores/session_store.ts) |
| Normative and plan docs | [`fscp_v2.md`](../security/fscp_v2.md) §6.3/§6.5/§9/§14/§17; [`ADR-27`](../adr/adr_27_fcs2_mobile_bootstrap_secret_boundary.md); [`implementation_plan.md`](implementation_plan.md) waves 32–143; [`fcs2_g1_readiness.md`](fcs2_g1_readiness.md); [`p7_4b_device_evidence.md`](p7_4b_device_evidence.md); [`fcs2_5a_evidence.md`](fcs2_5a_evidence.md) §7 |

## 8. Wave 140 human-gate run: PostgreSQL, browser, device (2026-12-11)

Wave 140 re-ran the locally executable human gates on the live stack: Docker `flora-local-postgres`
on `:55432`, `flora-api --features fcs2` on `:5290`, Next dev on `:3000`, Metro on `:8081`, and a
Samsung SM-S931B (Android 17) with `adb reverse` for 8081/5290.

**PostgreSQL** (machine-local wrapper `local/run_pg_tests_wave140.ps1`, log `local/pg_wave140.log`):

| Suite | Result | Notes |
| --- | --- | --- |
| `fscp_v2_pg` | 6 passed / 2 failed | the two pre-existing reds: Windows 100-ns `expiresAt` comparison; `normal_rotation_cas_miss...` idempotency count 1 vs 0 |
| `organizer_v2_routes_pg` | 2 passed / 0 failed | organizer route evidence on a real database |
| `device_registry_pg` | 0 passed / 4 failed | no v1 table `flora_core.user_device_keys` in the v2-only database |
| `franking_reports_pg` | 2 passed / 5 failed | same missing v1 table plus the 100-ns class; the suite is not part of CI |

This refreshes §6, item 7: the messaging and organizer suites were re-run after wave 98 with the
same picture, so they are no longer "not re-run". The legacy suites stay red by design on a
v2-only schema.

**Browser E2E** (Chromium, isolated contexts `wave140-peer`/`wave140-peer2`; accounts
`wave140peer1@example.com`/`wave140peer2@example.com`): both accounts completed the v2 bootstrap
and have an `active` epoch and an `active` device in the database. First contact produced the
banner, and the list preview decrypted. The safety number matched character for character on both
sides: `3e9cb947 9ed7d83f 2864da4b e9fce90f e193ccb2 819bc1e7 740663e0 e56f7381 da1fda21 2ef20288
7042fd66 ea1a3399 ad8b7c73 c17671f1 45c88f97 377d6fb4`. Live SSE delivery landed in an
already-open thread without a reload, which closes the wave 137 residual in §6, item 5. After a
reload every message stayed decrypted and the first-contact banner did not return (durable
anchors). Not covered: browser rebind (still no lever) and groups (v1-only per D17).

**Device run** (SM-S931B): the production APK was installed under `aboba`, an account without a v2
epoch or device in the database. A separate debug dev-client `social.flora.mobile.dev` was
installed (the production build was not touched), and the `wave140peer1` login through the local
API succeeded. The thread renders «Расшифровка…» and the first-contact banner, but the recovery
sheet is the v1 `FscpUnlockSheet` (`restoreWithAccountPassword` → `syncOnLogin` → v1 key backup),
not a v2 enrollment flow. Entering the password and the passphrase created no pending v2 device
(the database still lists only the web device `53191f81-…`). Device v2 receive/send therefore
stays blocked by the missing v2 restore/enroll UI (`P7-4b`/W9d, ADR-27), not by the environment.

**Android build hygiene found on the device runs:** the Flora libraries link with 16 KiB page
alignment. `.cargo/config.toml` sets `-Wl,-z,max-page-size=16384` for the three Android targets,
and `llvm-readelf -l` shows `LOAD Align 0x4000` for `libfscp_mobile_ffi.so`,
`libflora_client_ffi_jni.so` and `libfrc_i_mobile_ffi.so` on arm64-v8a, armeabi-v7a and x86_64.
The rebuilt debug APK (435 462 140 B) was installed on 2026-12-12; at install time the on-device
`base.apk` was byte-size-identical to the built file, and `zipalign -c -P 16 -v 4` reported
`Verification successful`. On the device ABI (arm64-v8a, 47 packaged libraries)
`libgesturehandler.so` and `libsentry.so` are now `0x4000` too; the nine ffmpeg-kit libraries
(`libavcodec`, `libavdevice`, `libavfilter`, `libavformat`, `libavutil`, `libffmpegkit`,
`libffmpegkit_abidetect`, `libswresample`, `libswscale`) remain `0x1000`, and the install-time check
flags exactly those nine (`NativeLibraryHelper: PAGE_SIZE_APP_COMPAT_FLAG_ELF_NOT_ALIGNED` ×9).
The 32-bit ABIs still carry third-party prebuilts at `0x1000` (an NDK default for those AARs) while
all Flora libraries are `0x4000`. The Samsung «Совместимость приложений Android» dialog is not a
reliable per-library source: it lists all 47 libraries, most as «неизвестная ошибка», and reappears
on every start (uiautomator dump), whereas the installer log names the nine ffmpeg libraries as
`LOAD segment not aligned`; the app runs under the 4 KiB compatibility mode. A 16 KiB ffmpeg-kit
replacement is not available from the current AAR source (`NooruddinLakhani/ffmpeg-kit-full-gpl`
v1.0.0); the maintained fork `ffmpegkit-maintained/ffmpeg` v7.1.7-lts publishes arm64-v8a/x86_64
AARs only, so the swap needs a separate decision on 32-bit ABIs and a media-path re-check. Metro's
fallback watcher crashed on transient files under `target/`, so `apps/mobile/metro.config.js` now
blocks that tree and the `expo prebuild` staging folder. An `expo prebuild --clean` run deleted
tracked native-shell files under `apps/mobile/android`; they were restored with
`git checkout -- apps/mobile/android`, and the untracked dev package directory was removed again
after the 2026-12-12 run.

Status: the browser live-delivery and PostgreSQL items above are closed; `5b-mobile` remains open
behind `P7-4b`/W9d, so `FCS2-5b` and `FCS2-G1` stay open.

## 9. Waves 142–145: mobile preview, identity warnings, safety modal, FFI artifact, install guard, APK (2026-12-12)

Waves 142–143 answer the wave 138 residual "the service has no UI consumer": the identity-warning
layer and the safety-number UI are mounted in the open DM screen, and the list preview no longer
persists state. The figures below are the wave acceptance results; this document slice re-ran only
the documentation gates (§4), and the full workspace gates are not re-measured here. Waves 145 add
the install guard and the APK packaging proof.

**Preview receive (wave 142).** Native `NativeV2Stores::preview_clone` and
`receive_dm_preview` run the checked receive on a disposable copy of the receive state, and the
FFI surface gained event 18 `FSCP_V2_RECEIVED_PREVIEW` / command 21
`FSCP_V2_RECEIVE_DM_PREVIEW` with `ALL_EVENTS_MASK = 0x3ffff`. The TS bridge, `v2.ts` and
`v2_host.ts` expose `receiveDmPreview`; `v2_preview.ts` calls it through a host wrapper
`{receiveDm: receiveDmPreview}`, so the list path no longer persists session, replay, stored-wire
or anchor state. The same wave added the `onIdentity` sink with the process-local warning queue
(dedupe by `(peerUserUuid, senderDeviceUuid, kind)`, cap 20) and the props-only banner, plus the
safety-number UI logic and the props-only modal. Full mobile at wave 142 acceptance: 1687/1687
(145 files).

**DM-screen wiring (wave 143).** Both layers are wired in
`apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`: `onIdentity` records warnings, the
peer-scoped local list feeds `V2IdentityWarningBanner`, the `ChatMoreMenu` item opens
`V2SafetyNumberModal`, and the modal state machine `idle|loading|ready|unavailable|error` runs
through `createV2ChatSafetyController` + `createV2SafetyService` + `createV2SafetyStateStorage`.
The peer wire is the newest inbound `fscp2:` payload from the loaded messages. New controllers
`v2_chat_warnings.ts` and `v2_chat_safety.ts` carry 26 tests (11 + 15). Full mobile: 1713/1713
(147 files, +2 files and +26 tests over 1687); typecheck pass; eslint 0 errors (8 pre-existing
warnings).

**FFI artifact (waves 143b/143d).** The cross-build scripts
`apps/mobile/scripts/build_flora_client_ffi_android.ps1` and `..._ios.sh` built
`flora-client-ffi` without `--features fcs2`, so a script-built library had no v2 dispatch at all:
event 18 / command 21 and every earlier v2 command were absent. The module's
`android/src/main/jniLibs` had no `libflora_client_ffi.so` (gitignored output), and the dev APK
built on 2026-12-12 11:17 also lacked it, so `floraV2Runtime.available()` would be false on the
device. Wave 143 rebuilt the three ABIs with `--features fcs2` (`cargo ndk`): `arm64-v8a`
3 427 696 B, `armeabi-v7a` 2 400 180 B, `x86_64` 3 556 080 B, `LOAD Align 0x4000`; wave 143d added
`--features fcs2` to both scripts and updated the README.

**Install guard (wave 145a).** `scripts/mobile_android_env.ps1` gained
`Test-FloraClientFfiAndroidNativePresent($repoRoot)` and
`Ensure-FloraClientFfiAndroidNative($repoRoot)`. The test requires
`apps/mobile/modules/flora_client_ffi/android/src/main/jniLibs/arm64-v8a/libflora_client_ffi.so` to
exist and to be no older than `Cargo.lock`, `products/flora_client/crates/flora_client_native` and
`products/flora_client/crates/flora_client_ffi`; the ensure helper rebuilds the three ABIs through
`apps/mobile/scripts/build_flora_client_ffi_android.ps1` when the library is missing or stale and
re-checks existence after the build. `scripts/mobile_install_debug_android.ps1` calls the guard
before Gradle, adds `$clientFfiJustBuilt` to the skip and uninstall conditions, and prints the
reinstall reason, so a missing or stale library forces an APK reinstall. Acceptance (wave 145a):
the two functions resolve, `present=True` on this tree, PowerShell `ParseFile` reports 0 errors for
both scripts, `git diff --check` clean. The install script itself was not executed: there is no adb
device, and it performs a destructive prebuild.

**APK packaging proof (wave 145b).** A development-variant debug APK was built from this tree
without a device through the machine-local wrapper `local/build_dev_apk_wave145.ps1` (environment
init, `APP_VARIANT=development`, NDK `27.1.12297006`, `expo prebuild`,
`gradlew :app:assembleDebug`): `BUILD SUCCESSFUL in 4m 51s`, 894 tasks, exit 0. The APK is
`apps/mobile/android/app/build/outputs/apk/debug/app-debug.apk`, 443 014 146 B, mtime 2026-12-12
13:27:55. `zipinfo` lists all six expected libraries: `lib/arm64-v8a`, `lib/armeabi-v7a` and
`lib/x86_64` each carry `libflora_client_ffi.so` and `libfscp_mobile_ffi.so`. Afterwards
`apps/mobile/android` was restored to HEAD (`git checkout -- apps/mobile/android`, then removal of
the untracked `java/social/flora/mobile/dev/` and `libs/ffmpeg-kit-full-gpl.aar`);
`git status --porcelain -- apps/mobile/android` is empty. Install and launch were not performed: no
device.

**Residual.**

- Device install and E2E remain blocked: `adb devices` is empty, so the wave 145b APK was neither
  installed nor launched and the v2 path is still unverified on hardware.
- The restored `apps/mobile/android` contains no generated dev flavor, so `assembleDebug` must be
  repeated with the same machine-local wrapper (`local/build_dev_apk_wave145.ps1`) before a device
  run; the wrapper itself is not committed.
- The 443 014 146 B APK stays on disk under the gitignored
  `apps/mobile/android/app/build/outputs/apk/debug/` and is not committed; a clean checkout does not
  contain it.
- The groups path still shows no identity warning (v1-only, D17); the warning queue remains
  process-local, and the owner-wide `drain` seed stays the recorded limitation.
- The full workspace gates were re-run on this tree by wave 144a (2026-12-12): `fmt` pass; clippy
  workspace default and `--features fcs2` 0 warnings; workspace tests default 3201 passed / 0 failed
  / 7 ignored and fcs2 4025 / 0 / 7; `cargo deny` ok; architecture 79 crates; purity 133 files / 0;
  feature-map self-test 48/48; `npm run ci` 2708 passed / 0 failed / 5 skipped; paths 3566/0;
  doc-lint 157/0.
- `FCS2-5b` stays `partial` (UI mounted and the APK packaging proven at wave 145b, no device install
  or E2E); `FCS2-5a` stays open on mobile device evidence; `FCS2-G1` and `FCS2-G2` stay open.
