# Execution record — agent waves, review owners, verification/context budget (P0-E1)

**2026-11-26 (директива пользователя):** implementation-first, без календарных дедлайнов; signature-компоненты human-only пунктов waived; production-гейты (P3-G, provisioning, canaries, W7c) — release-чеклист оператора, не блокеры реализации. Реестр — [`human_gates_closure.md`](human_gates_closure.md).

**FCS2-G0 closure — historical record 2026-11-27 (superseded by the re-opening below).** Owner: FCS-2 program owner (product owner role, D47); signature component waived 2026-11-22; no named individual invented. Evidence: [`fscp_v2.md`](../security/fscp_v2.md) revision 13, `FCS2-1f`, D40–D52, final independent FCSp/security/architect re-review 2026-11-27 (S8–S17/M24–M38), `npm run doc:lint` green. Result: `FCS2-G0` was closed at revision 13; code start was planned at `FCS2-2`; `FCS2-G1/G2` open. Residual: G2 canary/audit/operator evidence per D50–D52.

**FCS2-G0 re-opened — 2026-11-27 (D53/B1). Status at re-opening (historical; closed 2026-11-28 — see the closure record below):** Revision 14 (R38–R45) changed normative bytes after the r13 closure without an independent review; revision 15 (B1–B3/M1–M11/m1–m5, D53–D61), revision 16 (M12–M15/m1–m7, D62–D64), revision 17 (M16–M18/m8–m11, D65–D66), revision 18 (M19/M20/m12–m14; D65 clarification, no new wire), revision 19 (D67–D68), revision 20 as amended (M1–M8, M39–M48) and revision 21 (M54–M56; exact-replay errata D37/D42, D34 owner/date; no new D and no new wire) are applied. **Status at re-opening: `FCS2-G0` re-opened pending final independent FCSp/security/architect review of revision 21 (`FCS2-1g`); code `FCS2-2` did not start until then; `FCS2-G1/G2` open.** G0/audit evidence cite the reviewed revision, not a hardcoded r13 (D51).

**FCS2-G0 closed — 2026-11-28 (final independent panel).** Owner: FCS-2 program owner (product owner role, D47/D53; user directive 2026-11-28; signature component waived 2026-11-22; no named individual invented). Reviewed state: revision 21 (2026-11-28; M54–M56 exact-replay errata D37/D42 + D34 owner/date; M57–M58 `e2e_security.md` sync; no new D, no new wire). Panel: independent FCS-2 reviewer + security reviewer + architect — all approve, 0 blockers / 0 majors. Evidence: ledger M1–M8/M39–M58 verified; `fscp_v2_review.md` §28; `npm run doc:lint` green (142 files, 0 broken links, 0 numeric/cross-doc); `npm run check:paths` green (2974 paths, baseline 0). Result: `FCS2-G0` closed; code starts at `FCS2-2`; `FCS2-G1/G2` open; G2 remains human-only (D50–D52, D12).

**FCS2-2 started — 2026-11-28.** First artifact: independent Python harness `tools/fscp_harness/` (pinned `kyber-py` 1.2.0 / `dilithium-py` 1.5.1 / `cryptography` 48.0.0 / `PyNaCl` 1.6.2; NIST ACVP FIPS 203/204 KAT; self-test 65 checks; goldens `ids_v2`, `pqxdh_v2`, `device_bundle_v2`, `ratchet_v2`, `canonical_v2`; deterministic regeneration). Rust slice behind build-time feature `fcs2`: `fscp_core::v2` — canonical JSON, `deviceKeyId`/DM `conversationUuid`/`sessionId`, the single hybrid Ed25519+ML-DSA-65 verifier (`ml-dsa` 0.1.2, Apache-2.0 OR MIT), and active `UserDeviceKey` v2 bundle verification consuming the harness goldens. Evidence: `cargo test -p fscp-core --features fcs2` (53 pass), default `cargo test -p fscp-core` (48 pass), `cargo clippy -p fscp-core --all-targets` with and without `fcs2` (`-D warnings`), `cargo fmt --all --check`, `validate_architecture_rust.ps1` (79 crates), `check_fscp_purity` (65 files), `check:paths`, `doc:lint` — green. Remaining FCS2-2: Rust ML-KEM combiner/PQXDH/ratchet, full envelope/media/backup domains, `ml-kem` `hazmat` removal + v2draft retirement, differential corpus. `FCS2-G1/G2` open.

**Статус:** Draft per-task mapping; item 25 accepted 2026-11-12; record-owner architect; unsigned. Документ фиксирует execution-разметку к [`implementation_plan.md`](implementation_plan.md) (§3–§13) и **не закрывает** P0-E1 как принятое: без named sign-off, без назначения моделей агентов (model routing — отдельный шаг, вне этого файла), без назначения людей (только роли).

**Нормативные источники:** [`implementation_plan.md`](implementation_plan.md) §0 (правила 1–12), §2.1, §3–§11 (task tables), §12 (потоки), §13 (review/verification protocol); [`w0a_decision_record.md`](w0a_decision_record.md) items 25/27 (execution premise, accepted 2026-11-12).

**Правила чтения таблицы:**

- Роли — только из словаря §13 и таблиц §3–§11: implementer, independent reviewer, integrator, security reviewer, perf/CI owner, product owner, architect, web lead, FSCP owner, client lead (Flora.Client lead), media owner, mobile lead, design, CI owner, Gov lead, host owner, shell owner, messaging owner, Social lead, infrastructure.
- «Security reviewer = yes» — ровно для множества §13 шаг 4: P0-D*, P2-S1, P2-S3, P2-F*, P3-1…P3-7, P3-G, P4-2a/P4-2b/P4-3/P4-4, P6-2, P6-3a/P6-3b/P6-4/P6-6, P7-1a/P7-1/P7-2/P7-3/P7-4. Для всех остальных ID — no.
- Integrator (merge-order, конфликты, прогон общих gates, residual registry — §13 шаг 3) участвует в каждой задаче и в строках не дублируется.
- «Security sign-off» в проверках плана (P0-D11, P0-D13, P2-S1, P6-3a, P6-3b; exit gates P2/P3/P4/P6/P7) исполняется security reviewer по §13 шаг 4; в human-only список §13 не входит и в колонке «Human-only sign-off» не дублируется.
- Если проверка human-only, в колонке «Verification gate» стоит `human-only: …` вместо команды — команды не выдумываются.

## 1. Per-task review-owner mapping (§3–§11, порядок плана)

| Task ID | Phase | Wave/stream | Implementer role | Independent reviewer role | Security reviewer (yes/no) | Verification gate (команда/evidence) | Human-only sign-off (yes/no + что) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| P0-D1 | P0 | W0a, decisions | architect (record-owner) | security reviewer + web lead | yes | Evidence: `status_matrix.md` — ADR-10 `accepted`, waiver отсутствует; item 31 с owner/date | no |
| P0-D2 | P0 | W0a, decisions | architect (record-owner) | design + web lead | yes | Evidence: запись ADR-04 accept/waive в `w0a_decision_record.md` с owner/date | no |
| P0-D3 | P0 | W0a, decisions | architect (record-owner) | security reviewer | yes | Evidence: `status_matrix.md` без дрейфа; ADR-10 accepted; ADR-23 status recorded | no |
| P0-D4 | P0 | W0a, decisions | architect (record-owner) | product owner | yes | human-only: именные подписи architect + security (W0a record §4); residual item 4 с owner/date | yes — именные подписи W0a (architect + security; residual item 4 — web + security) |
| P0-D5 | P0 | W0a, decisions | architect (record-owner) | FSCP owner + client lead + media owner | yes | human-only: sign-off таблицы `legacy_state_migration.md` / `client_state_envelope.md` / `signed_urls.md`; errata §5 записана до sign-off | yes — нормативные sign-off таблицы (FSCP + client lead + security + media) |
| P0-D6 | P0 | W0a, decisions | architect (record-owner) | security reviewer + mobile lead | yes | Evidence: записи items 35–43 с owner/date; choices 40–43 (DPoP, service JWT, i18n, ADR-23) зафиксированы | no |
| P0-D7 | P0 | W0a, decisions | architect (record-owner) | web lead + FSCP owner | yes | `node tools/doc_lint.mjs` green + contradiction check: ни один нормативный документ не содержит single `W2c1b` после `W7b2a2`; diff + sign-off web + FSCP + architect | no |
| P0-D8 | P0 | W0a, decisions | architect (record-owner) | mobile lead | yes | Evidence: записи items 12/22 с owner/date в `w0a_decision_record.md`; OTA policy подтверждена mobile lead | no |
| P0-D9 | P0 | W0a, decisions (post-P0 tracking, §2.1) | web lead | security reviewer | yes | human-only: item 4 closed/waived evidence до P6-1; residual registry без открытого item 4 | yes — Web Tier 1 named sign-off closure/waiver (web + security) |
| P0-D10 | P0 | W0a, decisions (full closure) | web lead | security reviewer | yes | Evidence: content 2026-11-22 — **mitigate** (`web_upstream_trust.md` §7); тест `compromised_upstream_mutations_are_rejected`; named sign-off pending | no |
| P0-D11 | P0 | W0a, decisions (full closure) | web lead | security reviewer | yes | Evidence: content 2026-11-22 — **`403` после окна**; запись в `web_upstream_trust.md` §7; contract tests double-submit/retry/cached result/expiry; named sign-off pending | no |
| P0-D13 | P0 | W0a, decisions | architect (record-owner) | FSCP owner + security reviewer | yes | Evidence: запись fallback window/date в `w0a_decision_record.md`; ссылки из P3-G/P6-3a; security sign-off (§13 шаг 4) | no |
| P0-D12 | P0 | W0a | — | — | — | tombstone / not used (ID зарезервирован, plan §3.1) | — |
| P0-B1 | P0 | W0a, baseline | perf/CI owner | architect | no | Evidence: шапка `baseline_capture.md` (commit hash, runner class, browser/OS, toolchain, CPU throttling) | no |
| P0-B2 | P0 | W0a, baseline | perf/CI owner | architect | no | Evidence: строки 1–3, 12, 14–15, 17–18, 20–21, 29 + TS 19/28 с hash артефактов; time-to-change metric definition записана | no |
| P0-B3 | P0 | W0a, baseline | perf/CI owner | architect | no | Evidence: строки 4–11, 13, 16, 22–27 = `N/A (new artifact)` + owner + absolute + first wave (`baseline_capture.md` §1.8) | no |
| P0-B4 | P0 | W0a, baseline | web lead | perf/CI owner | no | human-only: web lead signature на absolutes строк 12/13/27 | yes — web lead signature (baseline absolutes) |
| P0-B5 | P0 | W0a, baseline | perf/CI owner | architect | no | human-only: подписи baseline (perf/CI + architect + security); item 11/33 closed | yes — подписи baseline (perf/CI + architect + security) |
| P0-B6 | P0 | W0a, baseline | FSCP owner | security reviewer + client lead | no | Evidence: записи cadence/RPO в `w0a_decision_record.md` + `client_state_envelope.md` §6 (через record-owner, sequential после P0-D5); restore-drill plan recorded; verified end-to-end drill — P3-G | yes — sign-off security + FSCP (cadence/RPO record) |
| P0-E1 | P0 | W0a, execution | architect | CI owner | no | ID-set equality script (этот файл vs plan §3–§11) + `node tools/doc_lint.mjs` green; item 25 accepted 2026-11-12 | no |
| P0-E2 | P0 | W0a, execution | architect | client lead | no | Evidence: item 21 accepted 2026-11-12 (W0a record): 12 Flora.Client crates, 3 wasm profiles | no |
| P0-E3 | P0 | W0a, execution | web lead + mobile lead | architect | no | Evidence: ADR-23 accepted (Leptos); spike note (ADR-20 §10, ADR-22; Compose/SwiftUI + FFI, CSS/TT proof, DPoP/native binding notes) | no |
| P0-E4 | P0 | W0a, execution | CI owner | architect (record-owner) | no | Evidence: item 39; CI scope recorded (feature-matrix CI, auth adversarial suite, Next.js owner/SLA web + security, doc-lint numeric/cross-doc) | no |
| P0-E5 | P0 | W0a, execution | architect | CI owner | no | Evidence: item 24; `tools/architecture.toml` schema + generator owner записаны | no |
| P0-E6 | P0 | W0a, execution | web lead | architect | no | Evidence: `artifacts/contracts` paths + `apps/_shared` split plan (`server`/`ui`); первый коммит W0b готов | no |
| P1-1 | P1 | W0b, contracts | client lead | architect | no | CI `contract-schema` green; schema-diff; `bridge_abi_version` fixture | no |
| P1-2 | P1 | W0b, contracts | client lead | architect | no | `cargo test -p flora-client-api-contracts -p flora-client-request -p flora-client-state`; placement (validator) | no |
| P1-3 | P1 | W0b, FSCP skeletons | FSCP owner | client lead | no | `cargo test -p fscp-crypto -p fscp-core -p fscp-client`; purity CI; no I/O | no |
| P1-4 | P1 | W0b, FSCP state | client lead | FSCP owner | no | Evidence: round-trip fixture stub (`FscpState` contract, `ClientStateEnvelope` kind mapping) | no |
| P1-5 | P1 | W0b, client web profiles | client lead | CI owner | no | `cargo build -p flora-client-web --features core` и `--features fscp`; feature-matrix CI green; `wasm-entry` отсутствует | no |
| P1-6 | P1 | W0b, BFF/shell contracts | shell owner | host owner | no | `shell-contract` schema-diff + stub fixture (`form_token`/`RenderContext` provisional); snapshot version-mismatch fixture; `/flora-fscp-e2e` applied | no |
| P1-7 | P1 | W0b, architecture SoT | architect | CI owner | no | CI `architecture-docs` green; baseline registry covers P1 crates + `flora-auth-contracts` + `apps/*/server`; doc-lint red/green fixture | no |
| P1-8 | P1 | W0b, validator/allowlist | CI owner | architect | no | `pwsh ./tools/validate_architecture_rust.ps1` green; TS-inventory baseline зафиксирован; allowlist/server-adjacency/desktop/forbidden-crates red fixtures | no |
| P1-9 | P1 | W0b, `apps/_shared` | host owner | web lead | no | `cargo metadata`; docs link-check; workspace builds; `apps/_shared/web`/`apps/_shared/desktop` не созданы | no |
| P1-10 | P1 | W0b, CI wiring | CI owner | perf/CI owner | no | все P1 CI jobs green на baseline; `apps/web`/`apps/gov` typecheck/lint/test/audit jobs red/green | no |
| P2-S1 | P2 | Stage 1, W2a1s | messaging owner | FSCP owner | yes | `cargo test -p flora-auth -p fscp-core -p flora-messaging -p flora-api`; `contract-schema`; `flora-migrate` up/down + rollback test (или accepted security exception с owner/date); security sign-off (§13 шаг 4) | no |
| P2-S2 | P2 | Stage 1, W2a1 | web lead | client lead | no | `contract-parity` green; `/feed` consumer fixtures; `npm run typecheck` + workspace lint/test | no |
| P2-S3 | P2 | Stage 1, W2b1 | web lead | security reviewer | yes | login/refresh/2FA e2e; auth adversarial suite; logout-revoke/stolen-refresh/cookie/CSRF fixtures; epoch-check route-table test; stop-go/rollback ≤5 min evidence | no |
| P2-F1 | P2 | FSCP parity, W1a | FSCP owner | security reviewer | yes | regenerated vectors byte-identical (diff против `documents/test-vectors`); `cargo test -p fscp-crypto -p fscp-core`; zeroize/redaction/RNG; ratchet ≤2 ms p95 mid-tier | no |
| P2-F2 | P2 | FSCP parity, W1b | FSCP owner | client lead | yes | 25 `*.test.ts` ported; `cargo test -p fscp-client`; purity; fuzz; group fan-out 128 / key backup/restore / device recovery / organizer p95 ≤ TS baseline ×1.10 | no |
| P2-F3 | P2 | FSCP parity, review prep | FSCP owner | independent reviewer | yes | Evidence: review checklist + independent review package; vector freeze; no open P1/P2 | no |
| P3-1 | P3 | W2a2 transport | client lead | web lead | yes | contract fixtures + request parity; cutover `apiClient`/`authorizedFetch`/`realtimeApi`; `cargo test`; wasm build `core`; stop-go/rollback ≤5 min evidence | no |
| P3-2 | P3 | W2b2 auth/session | client lead | security reviewer | yes | login/refresh/2FA e2e; `cargo test -p flora-client`; wasm не видит access/refresh; native `TokenStore`/`SessionTransport` mock-OS-secure-store fixture; rollback evidence | no |
| P3-3 | P3 | W2c1a code SoT + shadow | FSCP owner | client lead | yes | vectors frozen; shadow round-trip `<origin>.shadow.v1`; legacy fixtures green на web adapter; TS fallback flag signed + downgrade fail-closed test; `cargo build -p flora-client-web --features fscp --target wasm32-unknown-unknown`; `fscp` ≤1.1 MB / startup ≤300 ms | no |
| P3-4 | P3 | W2c2 storage/keyring | client lead | FSCP owner | yes | tamper/cross-account/rotation/crash/two-tabs tests; `wrap_aead`/`wrap_nonce` uniqueness + nonce uniqueness 1M writes; `cargo test -p flora-client-api-contracts -p flora-client-state -p flora-client`; CI `client-state`; dry-run import evidence; production write/legacy wipe disabled | no |
| P3-5 | P3 | W2d domain mirrors | client lead | messaging owner + media owner | yes | FEP/FPP/FRC vectors; `cargo test -p flora-client -p flora-client-chat`; `cargo test -p fpp-core`; wasm builds economy/frc-i; новые крейты в `tools/architecture.toml` + drift/red fixture; no TS duplicate; `/flora-fscp-e2e` | no |
| P3-6 | P3 | W2c2 migration rollback | FSCP owner | client lead | yes | round-trip/rollback N−1/two-tabs/crash/cross-account fixtures; key-backup restore abort; CI `fscp-legacy-import` green | no |
| P3-7 | P3 | epoch check integration | client lead | shell owner | yes | mismatch/re-unlock test; shell `/api/fscp/epoch-check` route fixture; auth/rate-limit | no |
| P3-G | P3 | W2c2 production gate (post-exit, §2.1) | FSCP owner | security reviewer + integrator | yes | cohort key = salted `account_id`; staged canary metrics + exit/abort thresholds (P3-3); one-writer/Web Locks evidence; rollback N−1; production write enabled (non-chat); sealed vault presence evidence; fallback window per P0-D13 | yes — verified end-to-end restore drill + RPO (FSCP + security); staged canary 1%→10%→50%→100% (wait-state); read-only export/downgrade или signed data-loss acceptance (только data-loss) |
| P4-1a | P4 | W6b scaffold | web lead | design | no | `cargo test -p flora-tokens -p flora-ui -p view-id -p render-contracts`; parity CSS/Rust/Tokens scaffold; grid snapshot; i18n key/plural parity scaffold; closed MF1 list recorded; second-framework red fixture | no |
| P4-1b | P4 | W6b full (bridge post-P5-1, §2.1) | web lead | design | no | parity CSS/Rust/Tokens; grid snapshot; `cargo test -p flora-ui`; i18n parity en/ru/ar против MF1-списка | yes — i18n signed review (web + mobile + design) |
| P4-2a | P4 | W7a1 shell substrate | shell owner | host owner | yes | HTTP-conformance; cookie/CSRF fixture; single auth edge; shell-contract parity; final `form_token`/`RenderContext` schema-diff (post-P0-D10/P0-D11); epoch-check re-home fixture; thin-binary smoke + per-app server gates | no |
| P4-2b | P4 | W7a1 service identity + replay/form token | shell owner | security reviewer | yes | service-JWT rotation/revocation/non-shell probe 403/404; ReplayStore atomic consume/fail-closed/restart/multi-instance; `bridge_ticket`/`form_token` fixtures; after-window status per P0-D11; auth adversarial suite re-run; degradation matrix + runbook | yes — Redis HA provisioning (infrastructure + security, before P4-2b) |
| P4-3 | P4 | W7a2 SSR/SEO/no-JS | shell owner | web lead | yes | no-JS; asset parity; compromised-upstream test (mXSS/SVG/MathML/encoded/redirect/Set-Cookie); rewriter fail-closed; kill switch; snapshot version-mismatch/fallback test | no |
| P4-4 | P4 | W7a3 media/SSE/proxy | media owner | security reviewer | yes | expiry/tamper/scope/access; `flora-content`/`flora-messaging` signing tests; foreign `media_id` → 403; batch sign p95/N+1 absence; SSE ≥1k concurrent + reconnect/resync; native media sign Bearer→DPoP transition | yes — media-origin provisioning (web + infrastructure, before P4-4) |
| P5-0 | P5 | G1/G2 metrics | perf/CI owner | product owner | no | Evidence: `budgets.md` — G1/G2 метрика/порог + профиль + owner/date; G2 cache/navigation budget; значения до P5-1 (G1) / P5-3 (G2) | no (подписи perf/CI + product owner исполняются на G1/G2 gates P5-2/P5-4) |
| P5-1 | P5 | W7b1-ssr | web lead | architect | no | TTFB/LCP/dev velocity; a11y/SEO/no-JS; parity; exact 2–3 route set recorded (owner web lead) | no |
| P5-2 | P5 | G1 gate | web lead | architect | no | axe 0 critical/serious; keyboard; SEO/no-JS; dev velocity report по P5-0 (waived for G1 2026-11-22, W7c); per-browser CSP/TT/COEP + WebKit/Firefox; SSR encoding/XSS payloads | yes — G1 sign-off waived; G1 closed waiver-based 2026-11-22; screen-reader reduced to automated ARIA/AX smoke (human audit optional); WebKit Tab residual closed for G1 |
| P5-3 | P5 | W7b1-hydrated | web lead | client lead | no | INP/TBT/startup; route-group ≤2.0 MB + UI ≤0.7 MB compressed; hydration mismatch tests; snapshot field allowlist/no secrets; navigation budget | no |
| P5-4 | P5 | G2 gate | web lead | architect | no | a11y/IME/CSP/TT; per-browser matrix; goal metric/product-value threshold из P5-0; cache/navigation budget evidence | no — **architecture-first user decision 2026-11-22:** product-value study deferred until after architecture + TS removal; G2 un-declared; production cut blocked; signatures waived 2026-11-22 |
| P5-5 | P5 | remediation loop | web lead | architect | no | ≤2 цикла на проваленный гейт (§0.6); fixed scope + verification budget; evidence возврата в P5-1 (G1) / P5-3 (G2) | no |
| P6-0 | P6 | W6c naming (ADR-25) | architect + web lead | architect + web lead | no | mapping old→new отревьюен; `git mv` (case-only — двухшаговый); case-insensitive коллизий нет; `node tools/check_path_names.mjs` — пустой baseline; `cargo metadata`/`fmt`/`clippy`/`test --workspace`; `npm ci` + `npm run ci`; validator + `architecture_docs.py --check` + `doc-lint` + `check-client-web-features` + hydration E2E; diff только пути/manifests/links | no |
| P6-1 | P6 | W7b2a1 Tier 1 non-chat | web lead | architect | no | route-group matrix; per-route G1/G2 evidence (SSR/hydration/a11y/IME/SEO/no-JS + INP/TBT/startup); no hand-written TS UI для мигрированных routes; per-route dual-run + rollback by flag | yes — entry: W0a item 4 closed/waived (P0-D9 named sign-off) до Tier 1 rollout |
| P7-1a | P6 | W9a early slice (owner P6, §2.1) | mobile lead | FSCP owner | yes | FFI/bridge smoke/layout; capacity/null/overflow/alignment; `catch_unwind`/`panic=abort`; ASan/TSan; `cargo build -p flora-client-ffi --target aarch64-linux-android` / `--target aarch64-apple-ios`; Gradle/Xcode build; FSCP facade parity vs TS на Expo/RN; native-adapter legacy fixtures | no |
| P6-2 | P6 | W7b2a2 production chat | messaging owner | web lead | yes | FSM SoT gate; `flora-messaging` bootstrap contract/tests; chat-key wipe evidence + key-absence/origin check; organizer cache cleanup fixture; shadow chat-kinds absence; key-backup restore fixture (`messaging-no-active-device`); chat+UI route-group budget gate; cache/navigation budget re-run; origin-bridge matrix | yes — messaging-origin provisioning (web + infrastructure, before P6-2) |
| P6-3a | P6 | W2c1b-security | FSCP owner | security reviewer | yes | CI no TS fallback (non-chat); `apps/web/lib/fscp` + `products/fscp/ts` absence + import scan; `fscp_fallback_disabled` test; `/messages` smoke/E2E на wasm facade green (иначе chat feature-disable evidence); Expo/RN FFI parity green; bridge ABI additive; security sign-off (§13 шаг 4) | no |
| P6-3b | P6 | W2c1b-chat | FSCP owner | security reviewer + messaging owner | yes | canary exit/abort per `transition.md` §13; один релиз после canary exit; post-wipe abort — key-backup restore; sealed vault wipe evidence + wipe-scope coverage; CI `no chat TS fallback` red→green; security sign-off (§13 шаг 4) | yes — W2c1b-chat 30-day canary exit (wait-state); sealed vault wipe data-loss acceptance (security + FSCP, если wipe-scope не покрыт key-backup) |
| P6-4 | P6 | W7b2b DOM fragments | web lead | media owner | yes | a11y/keyboard/Playwright; media signed URL; origin-bridge matrix (share/collage); composer/collage sanitizer + share-export taint test; share export p95 ≤300 ms | no |
| P6-5 | P6 | W7c parity + sunset | web lead | architect + integrator | no | 0 hand-written production TS; one UI substrate evidence (`cargo tree`); per-route Next.js absence probe; per-route closure matrix; asset/a11y/IME/SEO parity; residual registry без открытых P1/P2 | yes — residual-topology acceptance (security + web + product); W7c time-to-change/defect-rate measurement (wait-state) |
| P6-6 | P6 | W8 Gov | Gov lead | web lead | yes | HTTP-conformance; Lighthouse; a11y/IME/SEO/no-JS; signed route list covers inventory floor (`apps/gov/app/**/page.tsx`), no route dropped; no-JS auth (proactive refresh, no replay after 401); Gov thin-binary smoke; 0 TS | yes — Gov route-list sign-off |
| P7-1 | P7 | W9a DPoP + route list + rollout policy | mobile lead | security reviewer + architect | yes | DPoP proof/binding/replay-cache topology/failure-mode tests; sticky-by-`jkt` failover replay test; post-gate plain Bearer rejection test; `cargo test -p flora-auth -p flora-api`; `flora-auth-contracts` verifier port + `flora-api` middleware boundary test; min-version/kill-switch/forced-update recorded | yes — Mobile route-list sign-off; DPoP gate (security + mobile lead; before W9c1 production) |
| P7-2 | P7 | W9b native modules | mobile lead | security reviewer | yes | module tests; permissions/background; push/deep-link contract tests; Expo-wrapper absence import/scan | no |
| P7-3 | P7 | W9c1 M1 | mobile lead | security reviewer | yes | device shell + 2–3 screens; IME/selection/focus/RTL/zoom; cold start; crash-free; internal/TestFlight-only до DPoP gate | yes — VoiceOver/TalkBack (device a11y, M1); DPoP gate evidence (record owner/date) |
| P7-3b | P7 | M1 gate | mobile lead | architect | no | Evidence pack: device shell, a11y/IME/selection/focus/RTL/zoom, cold start, crash-free, DPoP gate closed, i18n parity per P4-1b, min-version/kill-switch | yes — M1 sign-off (architect + product owner + security); i18n signed review |
| P7-4 | P7 | W9c2/W9c3 M2 | mobile lead | FSCP owner | yes | parity matrix; E2E FSCP; chat feature smoke (ABI additive); native media sign; DPoP gate evidence; security review (chat/FFI surface, §13 шаг 4) | yes — device a11y/IME (M2 evidence) |
| P7-4b | P7 | M2 gate | mobile lead | architect | no | Evidence pack: parity matrix, E2E FSCP, native media sign, a11y/IME, INP/startup/memory/app size | yes — M2 sign-off (architect + product owner) |
| P7-5 | P7 | W9d Expo cutover | mobile lead | client lead | no | no TS/Expo residual; import-scan: no `@flora/design`/`@flora/client-core`; mobile perf budgets (cold start ≤2.5 s / first interactive ≤3.0 s / INP p75 ≤200 ms / memory ≤200 MB / glue ≤500 строк / ≤30 KB); min-version/kill-switch evidence | yes — store review; staged rollout + crash-free gate (wait-state) |
| P7-6 | P7 | W9e TS removal | client lead | architect + integrator | no | empty allowlist или split/deferred с supported-consumer record; `products/fscp/ts` + `fscp-mobile-ffi` absent; Mobile per-route closure matrix vs `committed_routes.md` Mobile section; residual registry closed; CI no new hand-written TS | yes — W9e supported residual consumer named sign-off (security + web + product) |

**P3-5 owner/date — waived by user decision 2026-11-21.** Ранее §6.1 требовал named owners с date до старта P3-5; пользователь снял это требование: human-записи (owner/date, подписи, storage-budget, canary-пороги, RPO) не являются гейтом для P3-5/P3 exit. Роли-исполнители остаются прежними (client lead; FRC → media owner; FEP/FPP — named product owners), но date не требуется и не выдумывается. Waiver записан в журнал (`implementation_plan.md`, Wave P3-5).

## 2. Human-only checklist (§13; чек-лист, не утверждение о выполнении)

Ни один пункт ниже не отмечен как выполненный; это обязательные human-only гейты программы:

- [ ] Именные подписи W0a (architect + security + product owner) — **waived by user decision 2026-11-22 (signatures not required); P0-D9 still tracks item 4 closure record**
- [ ] Подписи G1/G2 (product owner + architect) — **G1 signature waived by user decision 2026-11-22 (signatures not required); G1 closed waiver-based 2026-11-22**; G2 signature waived by user decision 2026-11-22 (signatures not required); G2 declaration remains a separate status; waiver/residual — [`p5_g1_human_checklist.md`](p5_g1_human_checklist.md)
- [ ] P4 security sign-off P4-2a/P4-2b/P4-3/P4-4 (security reviewer; evidence и позиции — [`p4_security_signoff.md`](p4_security_signoff.md)) — **waived by user decision 2026-11-22 (signatures not required)**
- [ ] `signed_urls.md` named sign-off (media owner + security owner; ADR-10 content accepted 2026-11-22) — **waived 2026-11-22**
- [ ] P5-0 G1/G2 named sign-off (perf/CI + product owner; значения уже в [`budgets.md`](../perf/budgets.md)) — **waived 2026-11-22**
- [ ] P5-1 route-set named sign-off (web lead + architect; set — [`committed_routes.md`](committed_routes.md) §P5-1) — **waived 2026-11-22**
- [ ] ADR-04 accept/waive (design + web; статус — [`ADR-04`](../adr/adr_04_design_sot.md)) — **waived 2026-11-22**
- [ ] Shell media sign DTO placement (architect + web; варианты — [`p4_security_signoff.md`](p4_security_signoff.md) §6)
- [ ] KMS-backed `kid` distribution/rotation (infrastructure + security; before P4-4 closure)
- [ ] M1/M2 gate sign-off
- [ ] Route-list sign-off: Web Tier 1; Gov W8; Mobile W9a
- [ ] Residual-topology acceptance (security + web + product)
- [ ] W9e supported residual consumer (security + web + product; owner/date)
- [ ] DPoP gate (owner security + mobile lead; date; evidence = P7-1 DPoP topology/failure-mode tests + gate record)
- [ ] P6-3b sealed vault wipe data-loss acceptance (security + FSCP; owner/date; residual registry)
- [ ] W2c1b-chat 30-day canary exit (wait-state, owner/date)
- [ ] P3-G staged canary 1%→10%→50%→100% (wait-state, owner/date; FSCP + security)
- [ ] P3-G restore drill (обязателен) + read-only export/downgrade или signed data-loss acceptance (только data-loss; owner FSCP + security; owner/date)
- [ ] Screen-reader smoke G1/G2 — **G1 reduced 2026-11-22: automated ARIA/AX smoke 9/9 × 3 engines (`tools/a11y/ax_smoke.mjs`); human announcement audit optional, not a gate; `G1-R1` closed (structural)**; G2 open: checklist [`p5_g1_human_checklist.md`](p5_g1_human_checklist.md) §2
- [ ] G2 product-value study — **deferred by user decision 2026-11-22 (architecture-first): after architecture migration + TS removal; G2 un-declared; production cut blocked; no signature required**
- [ ] WebKit real Safari tab-to-links — **closed for G1 2026-11-22: app-side focus+Enter proven in WebKit; Tab-to-links is a Safari preference (platform); real Safari optional**
- [ ] i18n signed review (P4-1b) — **waived by user decision 2026-11-22 (signatures not required)**; runtime parity evidence stands
- [ ] Device a11y/IME M1/M2
- [ ] Store review W9d
- [ ] Redis HA provisioning (owner infrastructure + security; wait-state, owner/date; before P4-2b)
- [ ] Messaging origin provisioning (DNS/TLS/cookie domain/origin allowlist; owner web + infrastructure; wait-state, owner/date; before P6-2)
- [ ] Media-origin provisioning (DNS/TLS/origin allowlist; owner web + infrastructure; wait-state, owner/date; before P4-4)
- [ ] i18n signed review (web + mobile + design)
- [ ] W7c time-to-change/defect-rate measurement (wait-state, owner/date)
- [ ] W9d staged rollout/crash-free evidence (wait-state, owner/date)

## 3. Verification/context budget (§0.5, §0.6, items 25/27)

**Verification loop (§0.5, обязателен на каждую задачу):** implement → local gate → independent review → integration gate → evidence record. Реализация — ИИ-агентами; скорость не приоритет; дефицит — review и verification (item 27). Задача без проверки не закрывается (§0 правило 4).

**Capped remediation (§0.6):** ≤2 цикла на гейт, затем продуктовое решение. Открытый «remediation only» запрещён. Применение: P5-5 (G1/G2), любой проваленный гейт фазы.

**Agent-wave/context rule (items 25/27, accepted 2026-11-12):** execution — AI-implemented; agent waves, review, verification и context budget фиксируются этим record и не режутся при давлении сроков («verification not cut», item 27). Per-task mapping `task ID → review-owner` обязателен до старта P1 (§13); запись без per-task mapping не закрывает P0-E1. Контекст агента на волну ограничивается задачами одного потока §4 ниже; общие крейты/файлы меняются только sequential patch + integration gate (§12), что и является механизмом бюджета контекста: параллельный поток не читает и не пишет чужой набор файлов.

**Evidence standard (§13 шаг 5):** задача закрывается только с evidence = команда + вывод + hash отчёта; для UI — скриншот/Playwright. «done» без прогона запрещено (§13 «Запрещено»).

## 4. Waves/streams для оркестрации (§12, §2.1)

| Поток | Task IDs | Стартует после | Параллелизм / риск пересечения |
| --- | --- | --- | --- |
| P0 decisions | P0-D1…P0-D13 (P0-D12 — tombstone) | — | параллельно с P0 baseline/execution; запись `w0a_decision_record.md`/`status_matrix.md` — record-owner architect, sequential patch + integration gate |
| P0 baseline | P0-B1…P0-B6 | — | пишет только `baseline_capture.md` (P0-B6 — через record-owner после P0-D5) |
| P0 execution | P0-E1…P0-E6 | — | P0-E6 после P0-E5 |
| Stage 1 | P2-S1 → P2-S2 → P2-S3 | P1 | параллельно FSCP parity; общий `fscp-core` — sequential patch + integration gate |
| FSCP parity | P2-F1 → P2-F2 → P2-F3 | P1 | параллельно Stage 1 |
| P3 transport/auth | P3-1 → P3-2 | P2 (P2-S2) | writes: `profiles/core` |
| P3 code SoT/shadow | P3-3 | P2-F3 | параллельно P3-1; writes: `profiles/fscp`; общий `lib.rs`/`Cargo.toml` — sequential patch |
| P3 epoch integration | P3-7 | P3-1 + P2-S1 + P2-S3 | — |
| P3 storage/keyring | P3-4 | P3-3 + P3-1 + P3-2 + P3-7 | — |
| W2d domain | P3-5 | P3-1 + P3-4 | внутри P3 до exit; `flora-client-chat`/`flora-client` writes координировать; не параллелится со Stage 2B |
| P3 migration rollback | P3-6 | P3-3 + P3-4 | production write/legacy wipe выключены |
| P3-G production gate | P3-G | exit P3 + P0-B6 | post-exit gate (§2.1); открывает P4-2a |
| Stage 2B design | P4-1a; P4-1b | P3 (P4-1a); P5-1 (P4-1b) | P4-1b — bridge (§2.1), до P6-0/P6-1; `tools/architecture.toml`/§10.1/status-matrix — sequential patch |
| Stage 2B shell | P4-2a → P4-2b → P4-3 → P4-4 | P3-G + P4-1a (P4-2a) | общий `apps/_shared/server` — sequential patch; P4-4 — параллельная ветка от P4-3, join на P6-2 |
| G1/G2 pilot | P5-0 → P5-1 → P5-2 → P5-3 → P5-4; P5-5 (remediation ≤2) | P4-1a + P4-3 (P5-0) | P5-1 → P4-1b |
| Rollout | P6-1 → P6-2 → P6-3b; P6-4 после P6-2; P6-5 после P6-2/P6-3a/P6-3b/P6-4 | P6-0 + P5-4 + P4-1b + P0-D9 (P6-1) | P6-4 — sequential patch по chat route group |
| Naming wave | P6-0 (W6c) | P4-1b + стабильные пути P5-3; P6-1 не начат | writes: всё дерево путей/manifests/links; один поток, параллельные правки дерева запрещены; ADR-25 |
| W2c1b-security | P6-3a | P6-1 + fallback window (P0-D13) + P7-1a (или recorded ADR exception per §15) + P3-G | параллельно P6-2; `apps/web/lib/fscp`, `products/fscp/ts`, `@flora/client-core` FSCP subpath |
| Gov | P6-6 | P5-4 + P4-4 + P4-1b | параллельно P6-1…P6-5; writes только `apps/gov` + `apps/gov_web/server` + Gov i18n keys; shared design-SoT — sequential patch |
| Mobile | P7-1a (owner P6, после exit P3) → P7-1 (после P7-1a + P4-1a) → P7-2 → P7-3 → P7-3b → P7-4 → P7-4b → P7-5 → P7-6 | exit P3 (P7-1a) | параллельно Stage 2B; общие bridge/`flora-client`; DPoP gate before W9c1 production; P7-6 ждёт P6-5 + P6-6 |

**Cross-phase gates (§2.1):** P0-D9 (post-P0 tracking) → entry P6-1; P3-G (post-exit P3) → entry P4-2a; P4-1b (post-P5-1 bridge) → entry P6-0; P6-0 (W6c naming) → entry P6-1 (naming baseline пуст); P7-1a (early W9a slice, owner P6) → entry P6-3a (или recorded ADR exception per §15) и prerequisite P7-1.

**Правило разделения (§12):** один поток — один набор крейтов/файлов; общий крейт меняется только через sequential patch + integration gate; общие `tools/architecture.toml` и generated §10.1/status-matrix — тоже sequential patch + integration gate.
