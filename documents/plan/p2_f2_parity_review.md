# P2-F2 — FSCP parity review package

**Статус:** подготовлен 2026-11-17 (агентская часть F3). Независимый review — human-only, owner FSCP + independent reviewer.
**Scope:** W1b FSM parity (`implementation_plan.md` §5.2). TS SoT — `products/fscp/ts`; Rust kernel — `products/fscp/crates/fscp_client` (+ `fscp-crypto`/`fscp-core` из F1a).
**Правило:** пункт закрыт только при наличии проверки; транспортные residual-ы не входят в kernel-DoD и закрываются в `flora-client` (Stage 2A/P3).

## 1. Матрица 25 TS-тестов

| # | TS test (`products/fscp/ts/src`) | Rust (kernel) | Статус |
| --- | --- | --- | --- |
| 1 | `canonical_json.test.ts` | `canonical.rs` + `parity_tests.rs` | full |
| 2 | `envelope_roundtrip.test.ts` | `envelope.rs` + `parity_tests.rs` | full |
| 3 | `envelope_hardening.test.ts` | `parity_tests.rs` + `conversation_session.rs` (anti-DoS) | full |
| 4 | `fscp.test.ts` | `parity_tests.rs` (base64url/constants) | full |
| 5 | `golden_vectors.test.ts` | `parity_tests.rs` | full |
| 6 | `transcript_vector.test.ts` | `parity_tests.rs` | full |
| 7 | `web_parity.test.ts` | `parity_tests.rs` | full |
| 8 | `revoked_device_vector.test.ts` | `revoked_device_vector.rs` | full |
| 9 | `notification_preview.test.ts` | `notification_preview_tests.rs` | full |
| 10 | `group.test.ts` | `group_tests.rs` | full |
| 11 | `chat_organizer.test.ts` | `organizer_tests.rs` | full |
| 12 | `conversation_session.test.ts` | `conversation_session.rs` (unit-тесты) | full |
| 13 | `key_backup.test.ts` | `key_backup_tests.rs` | full |
| 14 | `device_recovery.test.ts` | `device_recovery_tests.rs` | full |
| 15 | `d2d_recovery_vector.test.ts` | `d2d_recovery_vector.rs` | full |
| 16 | `login_handoff.test.ts` | `login_handoff_tests.rs` | full |
| 17 | `franking_vector.test.ts` | `franking_vector_tests.rs` | full |
| 18 | `franking_wire.test.ts` | `franking_wire_tests.rs` | full |
| 19 | `franking_wire_vector_v1_1.test.ts` | `franking_wire_vector_v1_1_tests.rs` | full |
| 20 | `franking_bundle.test.ts` | `franking_bundle_tests.rs` | full |
| 21 | `franking_disclosure.test.ts` | `franking_disclosure_tests.rs` | full |
| 22 | `franking_disclosure_bundle_vector.test.ts` | `franking_disclosure_bundle_vector_tests.rs` | full |
| 23 | `bootstrap.test.ts` | `bootstrap_policy.rs` (pure policy) + `flora-client-fscp` (`resolve.rs`, `bootstrap.rs`) | full (transport-half ported in P3-2) |
| 24 | `sync_on_login.test.ts` | `flora-client-fscp` (`sync.rs`) | full (P3-2) |
| 25 | `hybrid_kem_vector.test.ts` | — | out of FCS-1 (FCS-2, ML-KEM) |

**Итог:** 24/25 — kernel parity + transport (P3-2); 1 FCS-2.

## 2. Известные пробелы (residual registry)

| Пробел | Owner | Когда закрывается |
| --- | --- | --- |
| ~~`bootstrap.test.ts`: 8 orchestration/resilience-кейсов~~ — **закрыто 2026-11-19** в `flora-client-fscp`: `resolve.rs` (18 тестов: resolve-дерево, owner-gate, identity) + `bootstrap.rs` (31: publish/sync/restore/finalize/retry) | client lead | closed (P3-2) |
| ~~`sync_on_login.test.ts`~~ — **закрыто 2026-11-19** в `flora-client-fscp`: `sync.rs` (21 тест: `ensure_key_backup_on_server`) + `tests/sync_on_login.rs` (16: `sync_fscp_on_login`) | client lead | closed (P3-2) |
| `hybrid_kem_vector.test.ts`: ML-KEM/ML-DSA | FSCP owner + security | FCS-2 program (вне rev 21.3) |
| ~~Perf-бюджеты FSCP (`budgets.md`): crypto ops/ratchet p95 ≤ TS × 1.10, ratchet ≤ 2 ms p95, group fan-out 128, key backup/restore, device recovery, organizer p95~~ — **частично закрыто 2026-11-19:** локальный ref замер (`desktop-local`) — все бюджеты PASS, отчёт [`fscp_perf_report.md`](fscp_perf_report.md); device-lab профили | perf/CI + FSCP | open: профили `web-mobile-low-end`/`mobile-ref`/`server-ref` (human/CI) |
| `ReviewV1.tuple = None` при негодной длине ключа/тега/подписи | FSCP owner | решение API `fscp-crypto` (не в kernel) |
| ~~`FscpBackupState::Missing` заполняется HTTP-вызывающим~~ — **закрыто 2026-11-19**: `resolve`/`ensure` ставят `Missing` по 404 | client lead | closed (P3-2) |
| ~~`withFscpRetry` / `FscpDeadline` / `classifyTransportFailure` — транспорт~~ — **закрыто 2026-11-19**: `flora_client_fscp/src/resilience.rs` (9 тестов, parity с TS построчно) | client lead | closed (P3-2) |

## 3. Заморозка векторов (SHA-256)

| Vector | SHA-256 |
| --- | --- |
| `fscp-message-transcript-v1.json` | `61beb1f46a2519e6424edd7f4eabeb2c3460f0fed58a71bc443b7da5ff822aa5` |
| `fscp-rke-wrap-key-v1.json` | `359d6662fb5e0a6ff87142ec0bae295e5a922e9fa8d8d4a7c9b3059960ce3e58` |
| `franking-v1.json` | `48c4ee207e414da79b469076862324285ecaabc3968a718b1a7e3bd20006a7e5` |
| `fscp-franking-wire-v1_1.json` | `9f32f65524d17ca6afa56060f02de81b392940a4033b6a9e728b24fcec3ae887` |
| `fscp-franking-disclosure-bundle-v2.json` | `1446890c8c4ec4cffbe5f8e9b9eb4ab217b6c92a171c7372686c80f285b3fbf4` |
| `fscp-revoked-device-v1.json` | `1e884912a3cae05a23d1f614995075ceac4cc374869c081bf515bdf271cad327` |
| `fscp-d2d-recovery-v1.json` | `0feb4bbb8c18fd8aa460ae17030f0193818b78ca5e913a0a9bdf194ac36b415d` |
| `fscp-notification-preview-v1.json` | `212b5ea268d8a8a5ba990e0351e5cfc71c2eae59cf7d4c39d47de1fb30d27045` |
| `fscp-hybrid-kem-v2draft-v1.json` (FCS-2, out) | `2de6151644b72870b5813392b950daa1bfe3d986e1477722cbc3fd011b0683c2` |

Правило: `documents/test-vectors/**` не редактируются вручную; изменение хеша — только регенерация из эталонной реализации.

## 4. Evidence (на 2026-11-17)

- `cargo test -p fscp-client` — **345 passed, 0 failed**.
- `cargo test -p fscp-crypto -p fscp-core` — 48 / 48.
- `cargo clippy -p fscp-client --all-targets -- -D warnings` — pass.
- `cargo fmt --all --check` — pass; `cargo check --workspace --all-targets` — pass.
- `node tools/check_fscp_purity.mjs` — 3 crates / 59 files / **0 violations**.
- `pwsh ./tools/validate_architecture_rust.ps1` — 61 crate.
- `node tools/doc_lint.mjs` — 112 files / 0 broken links / 0 numeric TTL / 0 cross-doc.
- `python3 tools/architecture_docs.py --check` — 61+2/28 in sync.
- Production-пути `fscp-client` без `unwrap()`/`expect()`; нет I/O, ambient clock/RNG, storage, network.
- `fscp-core`/`fscp-crypto` в F2 не менялись (F1a — единственные изменения крипто-ядра).
- **Perf (2026-11-19):** измерено локально — [`fscp_perf_report.md`](fscp_perf_report.md); harness `flora_client_fscp/benches/fscp_perf.rs`, TS-baseline `products/fscp/ts/src/fscp_perf.bench.ts`. Все бюджеты PASS на `desktop-local` (ratchet p95 0.029 ms ≤ 2 ms; max Rust/TS = 0.80); `web-mobile-low-end`/`mobile-ref`/`server-ref` — human/CI.
- **Transport (2026-11-19):** `bootstrap`/`syncOnLogin`/`ensureKeyBackupOnServer`/`resolve` портированы в `flora-client-fscp` (110 тестов).

## 5. Чек-лист независимого review

- [ ] Каждый ported-кейс сверен с TS; assert-ы не ослаблены (test-diff только additive).
- [ ] Крипто не дублируется: `fscp-client` — фасад/политика, не вторая реализация AEAD/HKDF/подписей.
- [ ] `fscp-core`/`fscp-crypto` не тронуты F2; purity 0; validator 61.
- [ ] Нет `unwrap()`/`expect()` в production-путях; нет I/O/ambient RNG/clock.
- [ ] Векторы не изменены (хеши §3); `documents/test-vectors/**` не редактировались.
- [ ] Transport-residual-ы имеют owner/date и не выдаются за kernel-DoD.
- [x] Perf-бюджеты: локальный ref замер выполнен (2026-11-19), все бюджеты PASS; профильные — human/CI с owner/date.
- [ ] Открытых P1/P2 в kernel нет; residual registry полон.

## 6. Вопросы к ревьюеру

1. Материализовать §4.4-кортеж в клиенте там, где `fscp-crypto` отказывает при негодной длине (policy в клиенте vs расширение crypto API)?
2. Плоский re-export (~65 имён) `fscp_client::franking` или публичный подмодуль?
3. Должны ли `FscpBootstrapStatus`/`FscpTransportFailureClass` переехать в `fscp-contracts` (их производит transport, UI читает через wasm-границу)?
4. Где живёт bootstrap-оркестратор (`resolveFscpMaterialOnDevice`): `flora-client-chat`, `flora-client-web` (профиль `fscp`) или отдельный `flora-client-fscp-*`?
5. `FscpLocalMaterial`/`FscpBootstrapResult` не `Clone`; как transport отдаёт результат в UI (move vs `Arc`)?
6. Владелец экземпляра `LoginHandoff` в wasm-профиле (один на профиль vs несколько)?
7. Поднимать ли `javascript_trim` до `pub` в `fscp-crypto` для точного JS-parity в non-crypto хелперах?
8. Wordlist recovery — `static` в `fscp-client` или общий генерируемый артефакт (`fscp-contracts` / test-vectors)?

## 7. Exit statement

Kernel-parity F2 закрыт для 24/25 TS-тестов: `bootstrap` orchestration и `syncOnLogin` портированы в `flora-client-fscp` (P3-2) вместе с `resilience`, keys и keyBackup-хелперами (`flora-client-fscp` — 110 тестов). 1 тест (`hybridKem`) — FCS-2, вне rev 21.3. P2-F2 **всё ещё не объявляется полностью закрытым** до: (a) perf-замеров (human/CI-only), (b) security sign-off (human). Transport-residual закрыт; открытых P1/P2 в kernel нет.
