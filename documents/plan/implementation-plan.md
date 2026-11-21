# Implementation plan — Flora target rev 21.3

**Статус:** execution breakdown (derived). Документ описывает **порядок работ**, а не новые архитектурные решения. При расхождении побеждает нормативный источник.

**Нормативные источники:**

- карта и решения — [`next-architecture.md`](../../next-architecture.md);
- волны и DoD — [`transition.md`](transition.md);
- статусы — [`status-matrix.md`](status-matrix.md);
- числа бюджетов — [`budgets.md`](../perf/budgets.md);
- оценки — [`estimates.md`](estimates.md);
- W0a-гейты — [`w0a-decision-record.md`](w0a-decision-record.md);
- committed routes — [`committed-routes.md`](committed-routes.md);
- Stage 2B — [`stage2b-rust-ui.md`](stage2b-rust-ui.md);
- Desktop — [`desktop-track.md`](desktop-track.md) (future reference, не план).

**Правило:** этот документ не дублирует DoD волн. Он отвечает на вопросы «что делать первым», «что от чего зависит», «чем закрывается фаза» и «что проверять».

**Rev 21.3 delta (2026-11-15):**

- `W2c1b` разведён на `W2c1b-security` (non-chat removal after fallback window, не гейтится `W7b2a2`) и `W2c1b-chat` (30-day canary после `W7b2a2`, затем chat TS removal); `W7c` зависит от обеих фаз.
- ADR-23 — `accepted` 2026-11-15: Leptos primary; Dioxus — contingency внутри Rust UI substrate; активация только записанным решением framework spike; superseding ADR не требуется; один substrate в production.
- Choices 40–43: native DPoP (ES256, per-device key, proof, `jti` replay cache, refresh family bound to `jkt`); shell→`flora-api` short-lived service JWT; i18n SoT ICU MessageFormat 1 subset; ADR-23.
- ReplayStore (Redis TTL registry для `bridge_ticket`/`form_token` + form idempotency; fail closed); `form_token` TTL 30/60 min; form idempotency 10 min; upstream kill switch; `ClientCacheSnapshot` — единственный client-side cache; `wrap_aead`/`wrap_nonce` policy.
- Desktop shell — не разрабатывается: Desktop-волны и Desktop-крейты не создаются; `W3/W4/W5a/W5b/W6` не входят в план; запуск — только новым ADR после `W7c`/`W9e`.

## 0. Правила планирования

1. **Фаза — это группировка волн для исполнения.** Волны и их DoD остаются в `transition.md`; ID задач ниже — execution-разметка, не новые волны.
2. **Календарных обещаний нет.** Сроки — только в `estimates.md` как FTE-недели сложности. Порядок и зависимости нормативны; длительность уточняется по факту.
3. **Одна фаза — один основной поток записи.** Параллельные потоки не пишут в одни и те же крейты/файлы без явного разделения.
4. **Каждая задача имеет:** deliverable, проверку, зависимости и review-владельца. Задача без проверки не закрывается.
5. **Verification loop:** implement → local gate → independent review → integration gate → evidence record. Реализация — ИИ-агентами; скорость не приоритет; дефицит — review и verification.
6. **Capped remediation:** ≤2 цикла на гейт, затем продуктовое решение. Открытый «remediation only» запрещён.
7. **`committed` ≠ `ready`.** Статус решения — в `status-matrix.md`; готовность к волне — по её entry-gate.
8. **Git:** изменения не коммитятся и не пушатся без явной просьбы пользователя.
9. **Rust-гейты фазы.** Exit gate каждой фазы, меняющей Rust-код, включает `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (`transition.md` §12); docs-only фазы — без них.
10. **Rev 21.3-решения не переопределяются планом.** `W2c1b` всегда пишется с суффиксом (`-security`/`-chat`); `W2c1b` без суффикса — только исторический aggregate label.
11. **Desktop не является фазой плана.** `desktop-track.md` — future reference; новые Desktop-крейты/волны/оценки не создаются до отдельного ADR после `W7c`/`W9e`.
12. **Новый крейт — регистрация в том же item.** P1 scaffold crates (P1-1…P1-6) регистрируются в P1-7 baseline registry; все post-P1 крейты — своим item: `tools/architecture.toml` (adjacency/owner), перегенерация §10.1/status-matrix, drift/red fixture; без этого item не закрывается.

## 1. Текущая точка

**Target — rev 21.3.** Product scope: Stage 1 + Stage 2A full + Stage 2B + Mobile + W2d/chat; Desktop — reserved. Web — Leptos; Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core; core — Rust everywhere.

**W0a:** product owner signed 2026-11-12. **W0b заблокирован** пятью группами гейтов:

| Гейт | Что закрывает | Владелец |
| --- | --- | --- |
| ADR-10 accepted | production chat и messaging origin; waiver запрещён | security + web |
| ADR-04 accepted/waived | W6b и design-SoT | design + web |
| ADR-09, 11–15 accept/waive; ADR-10 accept only | item 30; зависимые волны | architect |
| Baseline rows 1–29 | W0b entry, item 11/33 | perf/CI |
| Named signatures + sign-off | W0a record §4, item 34 | architect + security + FSCP + media + Flora.Client lead |

Плюс W0b-scaffold, который не является архитектурным решением: `artifacts/contracts`, `apps/_shared` scaffold (`server`/`ui`), `tools/architecture.toml`, feature-matrix CI, auth suite scope, Next.js SLA, `doc-lint` numeric/cross-doc.

**Уже закрыто:** ADR-16 rev 20 + errata ADR-00/08; ADR-18/19/20/21/22 accepted; **ADR-23 accepted 2026-11-15**; review closure rev 20.1/20.2/20.4/20.6; baseline new-artifact правило (`N/A (new artifact)`); choices 40–43 записаны (DPoP, service JWT, i18n, ADR-23). **Web Tier 1:** product owner approved 2026-11-12; architect/security named sign-off — residual W0a item 4 (owner web + security), не блокирует W0b.

**W7a1 security gates (не блокируют W0b scaffold, но блокируют W7a1):**

- Next.js form trust model — accept vs mitigate (P0-D10);
- form-token contract closure — ordering, статусы, cache policy, anonymous rate-limit (P0-D11);
- service JWT + ReplayStore + upstream kill switch (P4-2a/P4-2b/P4-3).

**Mobile auth gates (не блокируют W7a1):** DPoP replay-cache topology + failure-mode test — P7-1/P7-3; W7a1 от DPoP не зависит.

## 2. Карта фаз

| Фаза | Волны | Цель | Entry gate | Exit gate |
| --- | --- | --- | --- | --- |
| **P0** | W0a | закрыть решения, baseline, подписи | — | W0b decision-side entry зелёный; scaffold — первые коммиты P1 |
| **P1** | W0b | каркасы, contracts, CI, validator | P0 | workspace/validator/CI зелёные; `wasm-entry` нет |
| **P2** | W2a1s, W2a1, W2b1 + W1a, W1b | Stage 1 product + FSCP parity | P1 | `/feed` + `/login`; vectors byte-identical; TS SoT |
| **P3** | W2a2, W2b2, W2c1a, W2c2, W2d | Stage 2A: Rust-домен за TS UI | P2 | code SoT Rust; shadow import; production write/wipe disabled до P3-G |
| **P4** | W6b, W7a1–W7a3 | Stage 2B foundation | P3 (P4-1a); P3-G (P4-2a…P4-4); P0-D10/P0-D11 (P4-2a/P4-2b); ADR-10 (P4-4); Redis HA provisioning (P4-2b); media-origin provisioning (P4-4) | single auth edge; W6b scaffold (P4-1a); HTTP/media/SSE/no-JS conformance; service JWT/ReplayStore/form token |
| **P5** | W7b1-ssr, W7b1-hydrated | G1/G2 pilot | P4 | G1 и G2 signed; cache/navigation budget |
| **P6** | W7b2a1, W7b2a2, W2c1b-security, W2c1b-chat, W7b2b, W7c, W8, W9a-early (`P7-1a`; §2.1) | rollout, chat, TS removal, Gov | P5; P4-1b; P3-G (P6-3a); ADR-10 (P6-2); messaging-origin provisioning (P6-2); P7-1a (P6-3a; или recorded ADR exception per §15) | committed route list 0 TS; no chat residual; `W2c1b-security` before `W7c` |
| **P7** | W9a–W9e | Mobile native UI + Rust core | P3 + P4-1a (W9a); P7-1a closed in P6 (§2.1); P6 (W9e); DPoP gate before W9c1 production | committed Mobile route list; no TS/Expo при отсутствии supported residual consumer (`W9e`) |

**P4-1b — post-P5-1 bridge, before P6-1; не P4 exit (§7).** **Desktop — не фаза.** `W3/W4/W5a/W5b/W6` не планируются; `apps/social-desktop`/`apps/gov-desktop` — README-only; `desktop-track.md` — future reference. Запуск — только new ADR after `W7c`/`W9e` (см. §11).

### 2.1. Cross-phase gates и early slices

| Item | Phase owner | Entry | Gate / closes |
| --- | --- | --- | --- |
| P0-D9 | P0 (post-exit tracking) | P0-D4 | P6-1 entry (W0a item 4) |
| P3-G | P3 (post-exit gate) | exit P3 | P4-2a entry |
| P4-1b | P4 (post-P5-1 bridge) | P5-1 | P6-1 entry |
| P7-1a | P6 (early W9a slice) | exit P3, P0-E3, P0-D6 | P6-3a entry (или recorded ADR exception per §15); P7-1 prerequisite |

## 3. Phase 0 — W0a closure

**Цель:** снять блокировку W0b, не меняя product scope. Дорожки P0-D (decisions), P0-B (baseline), P0-E (execution prerequisites) идут параллельно, кроме зависимостей, указанных в таблицах.

**Запись документов:** `w0a-decision-record.md` и `status-matrix.md` не редактируются параллельно; P0-D1…P0-D9, P0-D13 и P0-E4 фиксируют свои секции через одного record-owner (architect; item 4/31/39 — web + security) и sequential patch + integration gate; P0-B пишет только `baseline-capture.md`, кроме P0-B6 (запись в `w0a-decision-record.md` и `client-state-envelope.md` §6 — через record-owner, sequential после P0-D5); P0-D10/D11 пишут `web-upstream-trust.md`/`stage2b-rust-ui.md` после решения.

### 3.1. Decisions

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P0-D1 | ADR-10 accept | ADR-10 status `accepted`; запись item 31 с owner/date | нет waiver; §0.7 согласован | — |
| P0-D2 | ADR-04 accept/waive | ADR-04 решение до W6b | запись в W0a record | — |
| P0-D3 | ADR-09, 11–15 accept/waive; ADR-10 accept only; ADR-23 status/errata | item 30 закрыт по каждому ADR; ADR-10 accepted, waiver запрещён; **ADR-23 accepted 2026-11-15**, Dioxus — contingency only by recorded framework-spike decision | `status-matrix.md` без дрейфа; ADR-10 accepted; ADR-23 status | P0-D1 |
| P0-D4 | Named signatures | architect + security подписали W0a record §4; Web Tier 1 named sign-off — residual owner web + security (W0a item 4); residual фиксируется с owner/date; закрытие/waiver item 4 — отдельная задача P0-D9 (post-P0, target before P6-1/Tier 1 rollout) | подписи и дата; residual записан с owner/date; closure/waiver трекается в P0-D9 | P0-D1…P0-D3, P0-D6 |
| P0-D5 | Normative sign-off | подписаны `legacy-state-migration.md` (включая errata §5: native-adapter fixtures — P7-1a/W9a residual (closure — P7-1a; P7-1 regression), owner FSCP + Flora.Client lead + security, date; **errata §5 записывается FSCP + Flora.Client lead + security до sign-off**), `client-state-envelope.md` (item 20/23), `signed-urls.md` (media + security, включая Bearer→DPoP transition, W9a gate) | sign-off таблицы; errata §5 записана с owner/date до sign-off; Bearer→DPoP transition записан; signers включают Flora.Client lead (legacy) и media (signed-urls) — item 34/W0a record §5 | P0-D1, P0-D2, P0-D6, P0-D7 |
| P0-D6 | Ratify items 35–43 | native media (Bearer→DPoP transition at W9a gate), residual topology, `state_kinds`, `profile_id`/key meta, Next.js SLA; **choices 40–43: DPoP, service JWT, i18n ICU MF1, ADR-23**; owner/date; SLA value в item 39 | записи с owner/date; ADR-23 accepted; DPoP/service JWT/i18n решения записаны | P0-D3, P0-E4 |
| P0-D7 | Source-doc sync | `next-architecture.md` §0.5/§7.5/§15, `committed-routes.md` §Post-W7c, `transition.md` W0b row (`apps/_shared` logical split → web-only `server`/`ui`) и W9e, `stage2b-rust-ui.md` §3.17/§4, `architecture.md` target note §1.1/§2.0 и §9, `pre-execution-decisions.md` §4 приведены к правилу W2c1b split: `W2c1b-security` (non-chat; not gated on `W7b2a2`) + `W2c1b-chat` (after `W7b2a2`); `products/FSCP/ts` — `W2c1b-security` безусловно (единственное исключение — recorded ADR exception по триггеру P7-1a proof-fail, §15; re-entry до `W7c`); residual-consumer условие — `@flora/client-core`/`flora-design`/`products/fgce/bindings/ts` в W9e; ADR-23 status в §15; `signed-urls.md` §4.1/item 35 — Bearer→DPoP transition at W9a gate; `legacy-state-migration.md` §2.3 errata split: organizer-cache deferral to P6-2 (W2c2 non-chat import does not wipe organizer cache; TS `/messages` recreates it) + chat-kinds discard/no-import at P6-2 (shadow-namespace cleanup; messaging origin re-bootstraps); `products/fgce/bindings/ts` — existing generated, Desktop future reference; `w0a-decision-record.md` §2/item 14 и item 29 — append-only errata: item 14 — `apps/_shared` scaffold web-only (`server`/`ui`), `apps/_shared/web`/`apps/_shared/desktop` не создаются; item 29 — W2c1b split (`security`/`chat`), `W7c` зависит от обеих фаз | документы согласованы; diff + sign-off web + FSCP + architect с owner/date; errata item 14/29 и §2 записаны; doc-lint/contradiction check: ни один нормативный документ не содержит single `W2c1b` after `W7b2a2` (stage2b §3.17, architecture.md, item 29 синхронизированы) | — |
| P0-D8 | Close W0a items 12/22 | item 12: gRPC/protos archive + dual-run sunset plan (architect); item 22: OTA Mobile policy bundled-only v1 (mobile lead) | записи с owner/date в `w0a-decision-record.md`; dual-run sunset согласован с P6-5/W7c; OTA policy подтверждена Mobile lead | — |
| P0-D9 | W0a item 4 closure/waiver (post-P0 tracking) | Web Tier 1 named sign-off closed/waived with owner web + security, date, evidence; residual registry updated; target before P6-1/Tier 1 rollout | item 4 closed/waived evidence before P6-1; residual registry без открытого item 4; re-plan trigger, если не закрыт к P6-1 | P0-D4 |
| P0-D10 | Next.js form trust model | Решение: **accept residual** (компрометация Next.js = auth-edge incident; same-origin rendered forms в scope) **или mitigate** (shell-rendered state-changing forms / signed form schema / field allowlist); синхронизировать `web-upstream-trust.md` и `stage2b-rust-ui.md`; добавить compromised-upstream form-field test | запись решения с owner/date; спецификации не противоречат друг другу; тест «compromised upstream меняет поля → mutation rejected» или signed residual acceptance | P0-D3, P0-D7 |
| P0-D11 | Form-token contract closure | Детерминированный порядок: verify → idempotency lookup by token hash → atomic consume + in-flight → execute → store result; точные статусы (`403` vs `409`) после окна; `Cache-Control: no-store` для страниц с `form_token`; rate-limit/bot mitigation для anonymous no-JS форм; тесты double-submit/retry/cached result/expiry | запись в `web-upstream-trust.md`; contract tests; security sign-off | P0-D10 |
| P0-D13 | TS fallback window + forced date | Максимальное окно TS-fallback после `W2c2` и дата принудительного `W2c1b-security`; owner FSCP + security; превышение — feature-disable/release block | запись в `w0a-decision-record.md`; ссылка из P3-G/P6-3a; security sign-off | P0-D6, P0-D7 |

P0-D12 не используется (tombstone; ID зарезервирован).

### 3.2. Baseline

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P0-B1 | Freeze baseline commit | commit hash, runner class, browser/OS, toolchain, CPU throttling | шапка отчёта `baseline-capture.md` | — |
| P0-B2 | Measure current stack | строки 1–3, 12, 14–15, 17–18, 20–21, 29; TS baseline 19/28; time-to-change + defect/regression baseline; time-to-change metric definition (task class, sample, protocol) в `baseline-capture.md` | отчёты с hash артефакта; метрика time-to-change зафиксирована и используется P6-5 | P0-B1 |
| P0-B3 | Fill new-artifact rows | строки 4–11, 13, 16, 22–27: `N/A (new artifact)` + owner + absolute + first wave | правило §1.8 `baseline-capture.md` | P0-B1 |
| P0-B4 | Fix W0a absolutes | числа для строк 12/13/27 | web lead signature | P0-B2, P0-B3 |
| P0-B5 | Sign baseline | perf/CI + architect + security (media/SSE/crypto) | item 11/33 closed | P0-B2, P0-B3, P0-B4 |
| P0-B6 | Key-backup cadence/RPO | cadence/RPO, last-backup UX, stale/offline restore-drill plan (execution — P3-G); production envelope write gate включает RPO; запись — через record-owner, sequential после P0-D5 | запись в `w0a-decision-record.md`; `client-state-envelope.md` §6 (через record-owner); restore-drill plan recorded; sign-off security + FSCP; verified end-to-end drill — P3-G (human-only) | P0-D6, P0-D5 |

### 3.3. Execution prerequisites

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P0-E1 | Execution plan record | agent waves, review owner, verification/context budget | item 25 принят 2026-11-12; per-task/wave review-owner mapping присутствует и совпадает с §3–§13 | — |
| P0-E2 | Crate/feature budget | accepted budget | item 21 уже принят 2026-11-12 (W0a record) | — |
| P0-E3 | Framework + Mobile native spike | Leptos/Dioxus decision (ADR-23); Compose/SwiftUI + FFI spike; CSS/TT proof; DPoP/native token binding notes for W9a | ADR-20 §10; ADR-22; ADR-23; spike note | — |
| P0-E4 | CI scope record | feature-matrix CI, auth adversarial suite, Next.js maintenance owner/SLA (owner web + security; P0-D6 ratifies), `doc-lint` numeric/cross-doc | item 39; CI scope recorded | — |
| P0-E5 | `tools/architecture.toml` | schema + generator owner; decision IDs + canonical sources; `state_kinds` | item 24; schema/owner | — |
| P0-E6 | Scaffold plan | `artifacts/contracts` paths; `apps/_shared` logical split plan (`server`/`ui`; без новых `web`/`desktop` каталогов) | первый коммит W0b готов | P0-E5 |

### 3.4. Exit gate P0

**Decision-side P0 (блокирует P1):**

- [ ] все W0a items closed, waived или зафиксированы как residual/deferred с owner/date (ADR-10 — только accepted; item 4 — residual owner web + security, closure/waiver tracked by P0-D9; item 5 — owner Gov lead, W8 trigger; item 14 — owner host owner, первый коммит P1; items 12/22 — P0-D8; item 28 — budget decision closed, full-route-group measurement deferred to P4-1b/W6b per `budgets.md`; items 35–43 — P0-D6);
- [ ] ADR-10 accepted; ADR-04 accepted/waived; ADR-09, 11–15 recorded; **ADR-23 accepted**;
- [ ] choices 40–43 recorded: DPoP, service JWT, i18n ICU MF1, ADR-23;
- [ ] baseline rows 1–29 signed (measured или `N/A (new artifact)`);
- [ ] named architect/security signatures;
- [ ] три нормативных sign-off;
- [ ] P0-E1 execution plan record (per-task review-owner mapping), P0-E5 `tools/architecture.toml` schema/owner, P0-E6 scaffold plan closed; без них P1 не стартует;
- [ ] key-backup cadence/RPO + restore-drill plan (P0-B6); verified end-to-end drill — P3-G;
- [ ] P0-D13 fallback window/date recorded;
- [ ] `pwsh ./tools/validate-architecture-rust.ps1` зелёный;
- [ ] P0-D7 source-doc sync закрыт;
- [ ] P0-E3 spike decision recorded: Leptos/Dioxus (ADR-23), native Mobile (Compose/SwiftUI + FFI), CSS/TT proof; Stage 2B/Mobile entry требует его закрытия;
- [ ] W0b decision-side entry закрыт: W0a items 1–39 closed/waived/residual или deferred (item 4 — residual, closure/waiver tracked by P0-D9; items 5/14 — deferred; items 12/22 — P0-D8; item 28 — measurement deferred to P4-1b) с owner/date; baseline; подписи; scaffold-пункты (`artifacts/contracts`, `apps/_shared`, `architecture.toml`, CI scopes, validator) запланированы как первые коммиты P1 и не блокируют старт P1.

**Full closure P0 (блокирует P4-2a/P4-2b, не блокирует P1):**

- [ ] P0-D10/P0-D11 decisions recorded (form trust, form-token contract) — **before P4-2a/P4-2b**, не блокируют W0b scaffold.

**Post-P0 tracking (не блокирует P4; gate P6-1):**

- [ ] P0-D9 W0a item 4 closure/waiver tracked (post-P0, до P6-1/Tier 1 rollout).

**Не начинать до P0 decision-side exit:** W0b-крейты, Stage 2A wasm, Stage 2B UI, production chat, Mobile UI.

## 4. Phase 1 — W0b scaffolds

**Цель:** workspace, contracts и CI готовы к Stage 1/2A; production behavior не меняется; `wasm-entry` не создаётся.

**Граница P0/P1:** `w0a-decision-record.md` §2 смешивает entry criteria и первые W0b-коммиты. P0 закрывает decisions/baseline/signatures; P1 выполняет scaffold-пункты как свои первые коммиты. P1 не начинается, пока P0 decision-side не закрыт.

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P1-1 | Contracts schema + codegen | `flora-contracts-schema`; `artifacts/contracts` scaffold; `bridge_abi_version` schema (только ABI-конверт; `flora-client-bridge-contracts` — P7-1a, `media-signing-contracts` — owner P2-S1; в W0b не создаются); `fscp-contracts`; checked-in codegen | `contract-schema`; schema-diff; `bridge_abi_version` fixture | P1-9 |
| P1-2 | Client contract crates | `flora-client-api-contracts`, `flora-client-request`, `flora-client-state` skeletons; bridge-крейт — P7-1a | `cargo test -p ...`; placement | P1-1 |
| P1-3 | FSCP crate skeletons | `fscp-crypto`, `fscp-core`, `fscp-client`; purity CI; no I/O | `cargo test -p fscp-crypto -p fscp-core -p fscp-client`; purity | P1-9, P1-1 |
| P1-4 | FSCP state crate | `flora-client-fscp-state` skeleton; `FscpState` contract; `ClientStateEnvelope` kind mapping | round-trip fixture stub | P1-2, P1-3 |
| P1-5 | `flora-client-web` profiles | `core`/`fscp`; feature matrix; no `wasm-entry` | `cargo build ... --features core`; `cargo build ... --features fscp`; feature-matrix CI | P1-2, P1-3, P1-4 |
| P1-6 | BFF/shell contracts | `bff-contract`; `shell-contract` schema/codegen (`artifacts/contracts/shell`; `UpstreamContext`/`RenderContext`/`form_token`/`bridge_ticket`/SSE envelope shapes (`form_token`/`RenderContext` — stub only; final schema lands in P4-2a after P0-D10/P0-D11, before P4-2b); `ClientCacheSnapshot` schema/version, field allowlist, version-mismatch fallback); `apps/_shared/server` placeholder; `flora-api` listener/route partition test stub | `shell-contract` schema-diff + stub fixture (`form_token`/`RenderContext` marked provisional; final schema-diff in P4-2a after P0-D10/P0-D11); snapshot version-mismatch fixture; `/flora-fscp-e2e` applied; probe plan | P1-1, P1-9 |
| P1-7 | Architecture SoT | `tools/architecture.toml`; baseline registry for all P1 crates + `flora-auth-contracts` + `apps/*/server` thin binaries; generated §10.1/status-matrix; decision registry (ID → canonical source); `doc-lint` numeric TTL/cross-doc contradictions; drift CI | `architecture-docs` job; baseline registry covers P1 crates + `flora-auth-contracts` + `apps/*/server`; `doc-lint` red/green fixture | P0-E5, P1-1…P1-6, P1-9 |
| P1-8 | Validator + TS allowlist | per-crate adjacency; hand-written domain TS gate; реализация CI jobs `ts-allowlist`, `js-allowlist`, `native-bridge-allowlist`, `ts-import-boundary` + per-file LOC ratchet + red/green fixtures; baseline-файл инвентаризации hand-written TS (`apps/Web`, `apps/Gov`) до включения `ts-allowlist`; validator globs покрывают `apps/_shared/{server,ui}`; server adjacency red fixture; `forbidden_crates` rules для Desktop-reserved paths (`apps/_shared/desktop`, `apps/social-desktop`/`apps/gov-desktop` — README-only, `libs/ui-contracts`, `libs/fgui`, `libs/fgm`, `libs/fgfx`, `libs/fgt`, `libs/a11y`) | `validate-architecture-rust.ps1`; TS-inventory baseline зафиксирован; allowlist red test; server adjacency red fixture; desktop-crate red fixture (`apps/social-desktop`/`apps/gov-desktop`); forbidden-crates red fixture; §7.5 jobs red/green fixtures | P1-2…P1-6, P1-7, P1-9 |
| P1-9 | `apps/_shared` scaffold | Создание `apps/_shared/{server,ui}` первым коммитом P1, до новых крейтов; канонический путь — `apps/_shared/server` (не `apps/_shared/web/server`); `libs/flora-tokens` — единственный token-крейт (P4-1a), без `apps/_shared/tokens` package/path; `apps/_shared/web` и `apps/_shared/desktop` не создаются (Desktop reserved); физический `git mv` существующих путей — только по записанному ADR-исключению и измеренному path churn, блокирующему W0b, с evidence/owner/date | `cargo metadata`; docs link-check; workspace builds; path-churn evidence (если физический `git mv`) | P0-E6 |
| P1-10 | CI wiring | `contract-schema`, `contract-parity`, `feature-matrix`, `shell-contract` schema-diff + stub, `budget` (absolute + baseline × 1.10; red fixture), `doc-lint`; wiring jobs `ts-allowlist`, `js-allowlist`, `native-bridge-allowlist`, `ts-import-boundary` + LOC ratchet (реализация — P1-8); **явные `apps/Web`/`apps/Gov` typecheck/lint/test/audit jobs** (root `npm run ci` их не покрывает); `client-state`/`fscp-legacy-import` — создаются в P3-4/P3-6 | все jobs P1 зелёные на baseline; `apps/Web`/`apps/Gov` jobs red/green; `client-state`/`fscp-legacy-import` — wiring создан в P1, green — P3 exit (P3-4/P3-6) | P1-1…P1-8, P1-9 |

**Exit gate P1:** `cargo fmt/clippy/test`, `npm run ci`, validator, `cargo deny check`, §7.5 allowlist jobs (`ts-allowlist`/`js-allowlist`/`native-bridge-allowlist`/`ts-import-boundary` + LOC ratchet), contract jobs, `doc-lint` numeric/cross-doc, budget job, generated tables, **`apps/Web`/`apps/Gov` typecheck/lint/test/audit jobs red/green**; один client-domain артефакт на route group возможен, `wasm-entry` отсутствует.

## 5. Phase 2 — Stage 1 + FSCP parity

Две параллельные дорожки: P2-S (Stage 1 product) и P2-F (FSCP parity). Общий ресурс — `flora-client-request`/`state`; `fscp-core` — общий крейт: writes только sequential patch + integration gate (P2-S1 и P2-F1 не пишут параллельно).

### 5.1. Stage 1 product

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P2-S1 | W2a1s server prerequisites | auth DTO → `flora-auth-contracts`; `FscpEpochCheck` → `flora-messaging-contracts`; `fscp-core` validates primitives (`last_epoch`/`last_sequence`), `flora-messaging` maps; no `fscp-core → flora-messaging-contracts` edge; epoch store — owner `flora-messaging`, persisted + `flora-migrate`/rollback (default); ephemeral — только accepted security exception с owner/date; web internal route + native public `POST /fscp/epoch-check` — `flora-api` (Bearer + rate-limit until DPoP gate; DPoP-bound after W9a); **`media-signing-contracts` shared DTO**; `fscp-core` changes — sequential patch + integration gate (shared with P2-F1); schema export | `cargo test -p flora-auth -p fscp-core -p flora-messaging -p flora-api`; `contract-schema`; storage/migration decision recorded; если persistence — `flora-migrate` up/down + rollback test; иначе accepted security exception с owner/date; native epoch-check listener/route matrix (Bearer+rate-limit before DPoP gate; DPoP after W9a; internal route 404 на native listener); `media-signing-contracts` schema/fixture + registration in `tools/architecture.toml`/adjacency/generated tables + drift/red fixture; `flora-auth-contracts` adjacency/edges + drift fixture confirmed (baseline slot P1-7); security sign-off | P1 |
| P2-S2 | W2a1 contracts + consumer | generated contracts; `/feed` — один TS consumer; fixtures | `contract-parity`; consumer fixtures; `npm run typecheck` + workspace lint/test | P2-S1 |
| P2-S3 | W2b1 BFF + session security | cookies/CSRF, refresh rotation/reuse detection, `jti` idempotency, auth adversarial suite, CSP baseline; legacy BFF/session path + rollback ≤5 min; `/login` consumes generated auth contracts; shell proxy `/api/fscp/epoch-check` (auth/CSRF/rate-limit; bff route table) → `flora-api` internal route; `flora-client` web token-free; shell — единственный refresh owner; `flora-api` browser-facing Bearer-only after W7a + browser-path isolation | login/refresh/2FA e2e; auth suite; logout revoke refresh family + Clear-Site-Data + stolen-refresh → 401 fixture; lock on 401/renew failure; cookie/CSRF fixture; `/login` contract-parity; epoch-check route-table test; stop-go/rollback evidence (previous Next.js auth path + cookie/CSRF fixture; ≤5 min); `npm run typecheck` + workspace lint/test | P2-S2 |

### 5.2. FSCP parity

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P2-F1 | W1a crypto/canonical/wire | `fscp-crypto` + primitives `fscp-core` (sequential patch + integration gate, shared with P2-S1); Rust vector generators; differential transcript | regenerated vectors byte-identical; `cargo test -p fscp-crypto -p fscp-core`; zeroize/redaction/RNG; client crypto ops/ratchet p95 ≤ TS baseline × 1.10, ratchet ≤ 2 ms p95 mid-tier (`budgets.md` — client crypto ops/ratchet step) | P1-3 |
| P2-F2 | W1b FSM parity | `fscp-client` modules; parity matrix; property/negative tests; fuzz | 25 `*.test.ts` ported; `cargo test -p fscp-client`; purity; fuzz; group fan-out 128 / key backup/restore / device recovery / organizer p95 ≤ TS baseline × 1.10 with load fixture + vectors (`budgets.md` — FSCP group fan-out/key backup/restore/device recovery/organizer) | P2-F1 |
| P2-F3 | Parity review prep | independent review package; vector freeze; known gaps | review checklist; no open P1/P2 | P2-F2 |

**Exit gate P2:** Stage 1 product работает на `/feed` и `/login`; FSCP parity-target полон; crypto/FSCP perf budgets (`budgets.md` — client crypto ops/ratchet step + FSCP group fan-out); TS остаётся SoT; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run typecheck` + workspace lint/test; `validate-architecture-rust.ps1` + `cargo deny check` зелёные; security sign-off P2-S1/P2-S3/P2-F; `W2c1a` разрешён.

## 6. Phase 3 — Stage 2A

**Цель:** code SoT крипто/FSM → Rust; транспорт/auth/session/storage → Rust; shadow import legacy state; production write не включается.

### 6.1. Streams

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P3-1 | W2a2 transport | `flora-client-request` + `flora-client` core; `flora-client-web` `core`; SSE/backoff; legacy TS path/flag; rollback ≤5 min | contract fixtures; request parity; cutover `apiClient`/`authorizedFetch`/`realtimeApi`; no domain TS duplicate; `cargo test`; wasm build `core`; stop-go/rollback evidence; security review; `npm run typecheck` + workspace lint/test | P2-S2 |
| P3-2 | W2b2 auth/session | auth/session **state**/2FA flow в `flora-client`; web — token-free (refresh — shell); native — `TokenStore`/`SessionTransport`, core owns tokens via OS secure store; cutover TS UI; legacy TS auth path/flag; rollback ≤5 min; **DPoP binding — P7-1, не P3** | login/refresh/2FA e2e; `cargo test -p flora-client`; wasm не видит access/refresh; native `TokenStore`/`SessionTransport` + mock-OS-secure-store adapter fixture; no domain TS duplicate; stop-go/rollback evidence; security review; `npm run typecheck` + workspace lint/test | P3-1 |
| P3-3 | W2c1a code SoT + shadow | one cutover `W1a+W1b+W2c1a`; `fscp` profile; shadow import `<origin>.shadow.v1`; minimal `StateStore`/`ClientStateEnvelope` writer (P3-4 hardens keyring/meta MAC/rotation); TS fallback flag; legacy mapping/fixtures; shadow import exit criteria (`legacy-state-migration.md` §3/§5); canary thresholds from `transition.md` §13 + `legacy-state-migration.md` §4 (numeric exit/abort; owner/date; FSCP + security); cohort source = `account_id` + salt recorded with thresholds | vectors frozen; property/fuzz; shadow round-trip; minimal writer ownership recorded; all legacy fixtures green on web adapter (IndexedDB/WebCrypto); native-adapter fixtures — P7-1a/W9a residual (closure — P7-1a; P7-1 regression); `legacy-state-migration.md` §5 errata recorded in P0-D5 (owner FSCP + security; date), P3 exit closes web fixtures only; round-trip/idempotency; shadow readback; old/new tab fixture; old TS forced reload/feature-disable; TS fallback flag signed release/config + downgrade fail-closed test; XSS residual for transitional /messages recorded with owner/date; numeric canary thresholds recorded (`transition.md` §13/`legacy-state-migration.md` §4); fscp wasm build `cargo build -p flora-client-web --features fscp --target wasm32-unknown-unknown`; `fscp` ≤1.1 MB compressed / startup ≤300 ms (`budgets.md` — Web wasm `fscp` size/startup); production not touched | P2-F3 |
| P3-4 | W2c2 storage/keyring | `ClientStateEnvelope` + `MigrationRegistry`; DEK per kind; key meta MAC; `wrap_aead`/`wrap_nonce` policy (AES-KW без nonce или AES-GCM с CSPRNG nonce, unique per KEK, wrap limit + rotation); rotation; kill-switch (ratchet/keys preserved); CI job `client-state`; **dry-run production import; production write/legacy wipe disabled** | one-writer per profile + Web Locks; unknown-newer-version recovery-prompt; tamper/cross-account/rotation/crash/two-tabs; `wrap_aead`/`wrap_nonce` uniqueness/rotation; nonce uniqueness at 1M writes/key (12/24-byte); meta 1M-writes boundary; rotation boundary (`writes == write_limit - 1`, `== write_limit`, after rotation); kill-switch preservation test; storage-budget: metric/profile/absolute recorded in `budgets.md` before P3-4 start (owner perf/CI + client + security, date), measured ≤ absolute; `cargo test -p flora-client-api-contracts -p flora-client-state -p flora-client`; CI `client-state`; dry-run import evidence; rollback N−1; production write/legacy wipe disabled | P3-3, P3-1, P3-2, P3-7 |
| P3-5 | W2d domain mirrors | `flora-client-chat`; economy — `flora-economy-contracts` + `flora-economy-wasm`; personhood — `fpp-contracts` + `fpp-core`; frc-i — `frc-i` + `frc-i-wasm`; no additional Flora.Client crates for economy/personhood/frc-i (12-crate budget, item 21); no production chat | FEP/FPP/FRC vectors; `cargo test -p flora-client -p flora-client-chat`; `cargo test -p fpp-core`; `cargo build -p flora-economy-wasm --target wasm32-unknown-unknown`; `cargo build -p frc-i-wasm --no-default-features --target wasm32-unknown-unknown`; contract/version parity for `flora-economy-contracts`/`fpp-contracts`/`frc-i`; new crates registered in `tools/architecture.toml`/adjacency/generated tables + drift/red fixture; no TS duplicate; `/flora-fscp-e2e`; security review | P3-1, P3-4 |
| P3-6 | Legacy migration post-production abort/rollback | rollback/abort matrix; staged canary plan; key-backup restore abort fixture; CI job `fscp-legacy-import` | round-trip, rollback N−1, two-tabs, crash, cross-account/profile swap; key-backup restore abort; CI `fscp-legacy-import` | P3-3, P3-4 |
| P3-7 | Epoch check integration | client consumes `W2a1s`; shell `/api/fscp/epoch-check` route; mismatch/re-unlock test | auth/rate-limit; mismatch test; shell route fixture; security review | P2-S1, P2-S3, P3-1 |
| P3-G | W2c2 production gate (post-P3, before P4) | production import enabled для non-chat kinds (chat-kinds остаются в shadow до P6-2); legacy cleanup по `legacy-state-migration.md` §2.3 для non-chat (flat keys, LS profile); organizer cache и chat-kinds — P6-2 (production `/messages` остаётся TS до P6-2; TS воссоздаёт legacy organizer cache); shadow chat-kinds disposition: discard at P6-2 with shadow-namespace cleanup; no chat-kind production import; messaging origin re-bootstraps; rollback — key-backup restore; sealed vault `profiles`/`meta` сохраняется: non-chat rollback source — до `W2c1b-security`, chat rollback source — до `W2c1b-chat`; ADR-20 §5 exit criterion; staged canary 1% → 10% → 50% → 100%; legacy read-only до конца canary; **RPO/restore drill + read-only export/downgrade decision; production write не включается без RPO** | cohort key = salted `account_id` (`hash(account_id + salt)`; salt per release/cohort; `profile_id` — per-origin constant, not a cohort key); per-stage dwell/sample and stage exit/abort (separate from W2c1b-chat 30-day gate); numeric canary thresholds (P3-3; `transition.md` §13/`legacy-state-migration.md` §4) + staged canary metrics; one-writer/Web Locks evidence; unknown-newer-version recovery-prompt; key-backup restore abort fixture; old TS forced reload/feature-disable evidence; rollback N−1; production write enabled; legacy cleanup scope §2.3 (non-chat; organizer cache/chat-kinds — P6-2); sealed vault presence evidence; **verified end-to-end restore drill + RPO (обязателен); read-only export/downgrade или signed data-loss acceptance — только для data-loss, drill не заменяет (restore drill/data-loss acceptance — human-only per §13; agent records evidence)**; fallback window/date per P0-D13; security sign-off | P3-4, P3-5, P3-6, P3-7, P0-B6 |

### 6.2. Порядок внутри P3

1. P3-1 и P3-3 стартуют параллельно после P2; P3-2 после P3-1. Writes разделены: P3-1 — `profiles/core`; P3-3 — `profiles/fscp`; общий `lib.rs`/`Cargo.toml`/workspace — sequential patch + integration gate (§12).
2. P3-4 после P3-3, P3-1/P3-2 и P3-7 (epoch check до dry-run/production gate).
3. P3-6 после P3-3/P3-4; production write/legacy wipe остаются выключенными.
4. P3-5 после P3-1 и P3-4; P3-7 после P3-1, P2-S1 и P2-S3 (shell route); P3-4 — после P3-7 (epoch check нужен до dry-run/production gate).
5. P3-G — P3 post-exit gate (§2.1) после exit P3 и до P4-2a; P4-1a может стартовать после exit P3; production write/legacy cleanup включаются только в P3-G.

**Exit gate P3:** code SoT Rust; TS fallback жив; shadow import подтверждён; production envelope/legacy wipe выключены; **P3-G — отдельный `W2c2` production gate после exit P3, до P4**; `/feed` + `/login` на Rust domain; coverage для covered routes — ноль hand-written domain TS; CI `ts-allowlist`/`ts-import-boundary` зелёные; Stage 2A fscp wasm build (`--features fscp --target wasm32-unknown-unknown`) + `fscp` ≤1.1 MB / startup ≤300 ms; `wrap_aead`/`wrap_nonce` tests; P0-B6 RPO decision recorded; verified end-to-end restore drill — P3-G (post-exit); `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run typecheck` + workspace lint/test; `validate-architecture-rust.ps1` + `cargo deny check` зелёные; W2d domain mirrors (FEP/FPP/FRC vectors, `flora-client-chat` tests, no TS duplicate, `/flora-fscp-e2e`); security sign-off P3-1/P3-2/P3-3/P3-4/P3-5/P3-6/P3-7/P3-G.

## 7. Phase 4 — Stage 2B foundation

**Цель:** Rust shell, design system, SSR/SEO/no-JS, media/SSE/proxy, auth-edge security gates. Это ещё не rollout UI.

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P4-1a | W6b scaffold | `design/*.json` — единственный design-SoT; `flora-tokens` scaffold + i18n codegen — host-neutral `libs/*` (`libs/flora-tokens` — единственный token-крейт; owner web + design; token/i18n artifact contract; Mobile consumes generated Kotlin/Swift, без source-level зависимости на `apps/_shared`); `flora-ui` scaffold component set (owner `apps/_shared/ui`); `libs/view-id` + `libs/render-contracts`; **i18n SoT ICU MF1**; closed MF1 construction list (choice 42) frozen before start (owner design + web + i18n, date); Rust/CSS generation stub; **регистрация `flora-tokens`/`flora-ui`/`libs/view-id`/`libs/render-contracts` в `tools/architecture.toml` + adjacency + перегенерация §10.1/status-matrix**; единственный UI substrate (`leptos`) зафиксирован в `tools/architecture.toml`; второй UI framework-крейт запрещён без recorded framework-spike decision | parity CSS/Rust/Tokens scaffold; grid snapshot; i18n key/plural parity scaffold; closed MF1 list recorded with owner/date before start; `cargo test -p flora-tokens -p flora-ui -p view-id -p render-contracts`; validator adjacency для `libs/view-id`/`libs/render-contracts`; second-framework red fixture (второй UI-крейт отклоняется validator-ом); architecture-docs drift зелёный | P3, P0-D2, P0-E3 |
| P4-1b | W6b full | full `flora-ui` component set; published `flora-tokens` + i18n artifact/contract (Mobile Kotlin/Swift consumes contract, not `apps/_shared` source); Rust/CSS generation; **full i18n catalog/codegen + `i18n-parity` по закрытому списку конструкций MF1 (choice 42 в `w0a-decision-record.md`; список зафиксирован в P4-1a с owner/date)**; future Desktop consumption — только после отдельного ADR, сейчас не создаётся | parity CSS/Rust/Tokens; grid snapshot; `cargo test -p flora-ui`; post-P5-1 (не P4 exit); UI sub-budget ≤0.7 MB и route-group ≤2.0 MB проверяются на route-group gates (P5-3/P6-1/P6-2) — отдельного UI-wasm на P4-1b нет; full-route-group spike (W6b/W7b1 — joint with P5-1/P5-3; not a P4 exit condition); i18n parity en/ru/ar против закрытого списка конструкций MF1 (P4-1a); i18n signed review — human-only per §13 (not agent DoD); no Desktop work | P4-1a, P5-1 (full-route-group spike) |
| P4-2a | W7a1 shell/auth edge — shell substrate | `apps/_shared/server` (shared shell) + `apps/social-web/server`/`apps/gov-web/server` thin binaries; `ShellPolicy`; `shell-contract` full schema/codegen + generated `apps/_shared/server/schema` (`RenderContext`/`UpstreamContext`/`form_token` — final schema after P0-D10/P0-D11, supersedes P1-6 stub; `ClientCacheSnapshot`/SSE envelope); `bff-contract` parity; `flora-client-http`; cookies/CSRF/CSP; listener/route partition; epoch-check route re-home (`/api/fscp/epoch-check` → shell route table; auth/CSRF/rate-limit; internal route only on shell-facing listener); `UpstreamContext` public-key distribution (KMS/keyring, rotation) | HTTP-conformance; cookie/CSRF fixture; single auth edge; shell-contract parity; login form posts to shell; auth listener probe (shell-facing auth, native auth); epoch-check route re-home fixture; final `form_token`/`RenderContext` schema-diff (post-P0-D10/P0-D11; supersedes P1-6 stub); upstream-context test; key distribution/rotation evidence; `flora-client-http` + `apps/social-web/server`/`apps/gov-web/server` thin binaries registered in `tools/architecture.toml`/adjacency/generated tables + drift/red fixture; thin-binary smoke + per-app server gates (`fmt`/`clippy`/`test` with `--manifest-path` или root `--workspace`); rollback/stop-go (previous Next.js front-door + cookie/CSRF fixture); `/flora-fscp-e2e` applied; security review | P3-G, P2-S3, P0-E3, P0-D10, P0-D11, P4-1a |
| P4-2b | W7a1 shell/auth edge — service identity + replay/form token | **service JWT** (EdDSA, KMS `kid`, `aud=flora-api-internal`, TTL ≤5 min, refresh at 50%, overlap ≥ TTL + 60 s, rotation/revocation, non-shell probe 403/404); **ReplayStore** (Redis, atomic `SET NX PX`, key hash, fail closed; key kinds: `bridge_ticket` (TTL, origin/aud binding) + `form_token`; in-memory dev only; Redis HA provisioning — owner infrastructure + security, date before P4-2b); Redis instance — infrastructure-owned shared store with keyspace→owner map: `bridge:`/`form:` shell; DPoP replay cache — per-instance in-memory `flora-auth`, not this store; credentials/TTL-sweep/eviction owner infrastructure + security; no cross-module DB access; **`form_token`** (30/60 min, `aud=web-form`, single-use, anonymous binding, consumed marker, idempotency 10 min, in-flight 409, after-window status per P0-D11, clock skew ±60 s); **upstream kill switch**; `flora-api` browser-facing Bearer-only + browser-path isolation | service-JWT rotation/revocation/non-shell probe; ReplayStore atomic consume/fail-closed/Redis HA/SLO/restart/multi-instance; `bridge_ticket` TTL/origin-aud binding/replay/missing → fail-closed fixture; Redis HA provisioning evidence (owner infrastructure + security, date before P4-2b); form-token single-use/TTL/anonymous/idempotency/in-flight/expiry/no-store; after-window status per P0-D11; auth adversarial suite re-run; logout revoke + Clear-Site-Data + stolen-refresh fixture; per-endpoint degradation matrix + runbook (Redis/ReplayStore/form_token/upstream kill switch); server-ref: shell→flora-api hop ≤10 ms p95, SSR ≤50 ms p95 / RSS ≤256 MB / 5xx ≤0.1%; security review | P4-2a |
| P4-3 | W7a2 SSR/SEO/no-JS/assets | Rust DOM shell; SSR data-loading; asset pipeline; **upstream trust: allowlist rewriter, strip scripts/inline handlers/meta-refresh/preload, fail closed, compromised-upstream test, data-plane cache `private, no-store` + `Vary: Cookie`, kill switch**; `ClientCacheSnapshot` default for authenticated routes; public/SEO streaming without snapshot | no-JS; asset parity; compromised-upstream test (mXSS/SVG/MathML/encoded/redirect/Set-Cookie); proxy allowlist; data-plane cache cross-user isolation; rewriter fail-closed; kill switch; SSR data-loading; snapshot version-mismatch/fallback test; cache policy; security review | P4-2b |
| P4-4 | W7a3 media/SSE/proxy | signed URL via `media-signing-contracts`; batch sign `POST /internal/media/sign` for list/feed (signed-urls §4; batch DTO = array of single-sign request/response in `media-signing-contracts`; если shape меняется — schema/fixture/`contract-parity` extension, owner P2-S1); per-module signing/access (`flora-content` — general media; `flora-messaging` — chat attachments; KMS key/`kid` ring; foreign `media_id` → 403); native `POST /media/sign` (Bearer + rate-limit until DPoP gate; DPoP-bound after W9a); media origin (provisioning — human/infra entry gate per §13; owner web + infrastructure); SSE broker/cursor/resync (Redis pub/sub when >1 shell instance); observability | expiry/tamper/scope/access; batch sign page-level p95/N+1 absence/no-JS/refresh-on-403 (`budgets.md`); `flora-content`/`flora-messaging` signing/access tests; foreign `media_id` → 403; media-byte route internal; native media sign Bearer→DPoP transition; batch DTO contract parity; SSE caps; SSE ≥1k concurrent (`server-ref`); reconnect/resync; media-origin provisioning evidence (entry gate, human/infra); proxy hardening; egress; `/flora-fscp-e2e` applied | P4-2b, P4-3, P0-D1 |

**Порядок:** P4-1a стартует после P3; P4-1b — P4 bridge (§2.1) после P5-1 (full-route-group spike), не является P4 exit; P4-2a — после P3-G; P4-2b — после P4-2a; P4-3 → P4-4 последовательно после P4-2b (общий `apps/_shared/server` — sequential patch + integration gate). W7b1-ssr (P5-1) требует одновременно W6b scaffold (P4-1a) и W7a2 (P4-3), но W7a1 не ждёт полного design system; W6b full (P4-1b) — до P6-1.

**Exit gate P4:** single auth edge; shell-contract parity; W6b scaffold (P4-1a); Next.js upstream без cookies/CSP/CSRF; service JWT; ReplayStore; form token; upstream kill switch; per-endpoint degradation matrix/runbook; media sign и media-byte route; SSE caps; server-ref budgets: hop ≤10 ms p95, SSR ≤50 ms p95/RSS ≤256 MB, SSE ≥1k concurrent; no-JS public; upstream HTML trust; auth adversarial suite re-run; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run ci`; `validate-architecture-rust.ps1`; `cargo deny check`; security sign-off P4-2a/P4-2b/P4-3/P4-4; G1 inputs готовы.

## 8. Phase 5 — G1/G2 pilot

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P5-0 | G1 dev-velocity + G2 goal metric/threshold | запись в `budgets.md`: G1 dev-velocity метрика/порог и G2 product-value метрика/порог, профиль, owner/date; **G2 cache/navigation budget**; ссылки из P5-2/P5-4 | подписи perf/CI + product owner; значения зафиксированы до P5-1 (G1) и P5-3 (G2) | P4-1a, P4-3 |
| P5-1 | W7b1-ssr | Rust DOM shell + view-layer + `flora-ui` scaffold; exact 2–3 read-only routes без wasm, fixed at P5-1 start (owner web lead) | TTFB/LCP/dev velocity; a11y/SEO/no-JS; parity; exact route set recorded | P4-1a, P4-3, P5-0 |
| P5-2 | G1 | SSR quality gate + G1 sign-off (product owner + architect, owner/date) | axe 0 critical/serious; keyboard; screen-reader smoke (human-only per §13); SEO/no-JS; dev velocity report по метрике/порогу из P5-0 — обязателен для подписи; human-judgment record не заменяет порог: провал → capped remediation (P5-5, §0.6), waiver — только продуктовое решение с owner/date и записью в residual registry; per-browser matrix CSP/TT/COEP + WebKit/Firefox runs; SSR output encoding/XSS payloads; raw HTML/`innerHTML` ban; подписи | P5-1 |
| P5-3 | W7b1-hydrated | `wasm-entry` UI + `core`; hydration; entry contract; **`ClientCacheSnapshot` default authenticated; public/SEO streaming without snapshot; no client-side read-through** | INP/TBT/startup; route-group ≤2.0 MB + UI ≤0.7 MB compressed (`budgets.md`; P5-3 route-group gate); hydration mismatch tests; snapshot field allowlist/no secrets; navigation budget | P5-2, P5-0 |
| P5-4 | G2 | hydrated quality gate | a11y/IME/CSP/TT; per-browser matrix CSP/TT/COEP + WebKit/Firefox runs; goal metric и product-value threshold из `budgets.md` (P5-0); **cache/navigation budget: snapshot TTL/invalidation, prefetch, feed→profile→back navigation; opt-out only W0a with measured TTFB/LCP; no second cache; server-side read-through only public/non-user data**; подписи product owner + architect | P5-3, P5-0 |
| P5-5 | Remediation loop (G1 или G2) | ≤2 цикла на проваленный гейт; evidence; возврат в P5-1 (G1) или P5-3 (G2) | fixed scope + verification budget | P5-2 (fail) или P5-4 (fail) |

**Exit gate P5:** G1 и G2 signed; G2 route-group ≤2.0 MB / UI ≤0.7 MB compressed; cache/navigation budget validates; per-browser CSP/TT/COEP + WebKit/Firefox evidence; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run ci`; `validate-architecture-rust.ps1`; `cargo deny check`; W7b2a/W7b2b/W8 разрешены; при провале — capped remediation, затем продуктовое решение.

## 9. Phase 6 — Stage 2B rollout + W2c1b split

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P6-1 | W7b2a1 non-chat Tier 1 | Tier 1 non-chat routes в одном route group (`apps/Web/wasm-entry`); route-group artifacts; Tier 2 route groups — только отдельным ADR; **`W2c1b-security` может стартовать после fallback window, не гейтится P6-2** | entry: W0a item 4 closed/waived (P0-D9; web + security, owner/date) before Tier 1 rollout; route-group matrix; **per-route G1/G2 evidence (SSR/hydration/a11y/IME/SEO/no-JS; G2 INP/TBT/startup metrics) для каждого Tier 1 route; G2-метрики (INP/TBT/startup + a11y/IME), измеренные в P5-3 на том же Rust UI substrate, распространяются на остальные Tier 1 routes; P6-1 повторяет их per-route**; budgets; no hand-written TS UI для мигрированных routes (TS crypto/FSM остаются до `W2c1b-security`); per-route dual-run Next.js ↔ Rust; rollback by flag | P5-4, P4-1b, P0-D9 |
| P7-1a | W9a core/FFI/bridge — early slice for Expo/RN FSCP | `flora-client-ffi` без `chat`; `flora-client-native`; `flora-client-bridge-contracts`; bridge contract via FFI; generated Kotlin/Swift/Rust; `bridge_abi_version`/`ui_build_id` handshake; ABI additive; Expo native-module host glue; FSCP facade on Expo/RN via FFI; `apps/Mobile/AGENTS.md` (+ Expo docs) applied; no wasm UI; owner Mobile lead + FSCP + security | FFI/bridge smoke/layout; capacity/null/overflow/alignment; `catch_unwind`/`panic=abort`; command/cancel/backpressure; ASan/TSan; budgets (`budgets.md` — bridge/FFI; Mobile budgets — P7-5); native mobile security; `native-bridge-allowlist`; `flora-client-ffi`/`flora-client-native`/`flora-client-bridge-contracts` registered in `tools/architecture.toml`/adjacency/generated tables + drift/red fixture; bridge capabilities + confirmation; incompatible UI refused; Expo native-module smoke; `apps/Mobile/AGENTS.md` rules checked; FSCP facade parity vs TS on Expo/RN; `legacy-state-migration` §3 fixtures on native adapter (closes W2c1a residual); Android/iOS cross-build: `cargo build -p flora-client-ffi --target aarch64-linux-android` / `--target aarch64-apple-ios`; Gradle/Xcode build; no wasm UI; security review | P3 exit, P0-E3, P0-D6 |
| P6-2 | W7b2a2 production chat | messaging origin provisioning prerequisite (human/infra: DNS/TLS/cookie domain/origin allowlist; owner web + infrastructure; owner/date; §13 human-only) — entry gate before chat cut; `chat` profile; bridge `aud=messaging`; `flora-messaging` bootstrap cut (approve/key-backup); shell-origin chat keys wiped after approve/write; no E2E chat keys on shell origin; sealed vault остаётся rollback source до `W2c1b-chat`; organizer cache cleanup после chat cut (rebuild-only для TS до cut); verify `legacy-state-migration.md` §2.3 errata (organizer-cache deferral + chat-kinds discard) recorded by P0-D7; shadow chat-kinds cleanup (no chat-kind import); canary consumer | FSM SoT gate; messaging-origin provisioning evidence (entry gate, human/infra); `flora-messaging` bootstrap contract/tests; bootstrap/approve tests; chat-key wipe evidence; key-absence/origin check; organizer cache cleanup/plaintext-cache fixture; shadow chat-kinds absence/no-import evidence; §2.3 errata (deferral + discard) verified; key-backup restore fixture (`messaging-no-active-device`); post-wipe abort path; lock/logout; a11y/IME; chat+UI route-group budget gate (route group ≤2.0 MB; UI ≤0.7 MB; `chat` ≤1.3 MB compressed; startup до интерактивности ≤300 ms; fallback from W0a item 28); **cache/navigation budget re-run for chat route group (snapshot TTL/invalidation, prefetch, feed→profile→back navigation; §17 Stage 2B)**; canary-consumer readiness evidence (`W2c1b-chat`); epoch-check under bridge scope (`aud=messaging`, allowed/denied); origin-bridge matrix (wrong origin, replay, expired, cross-tab, missing ticket, ticket-in-URL absence, renewal, rate limit, CORS, logout/account switch) | P6-1, P4-1b, P4-2b, P3-5, P4-4, P0-D1 |
| P6-3a | W2c1b-security (non-chat; P7-1a — или recorded ADR exception per §15) | fallback window closes per P0-D13; non-chat TS crypto/FSM removal; `products/FSCP/ts` removed; `apps/Web/lib/fscp` removed; `@flora/client-core` FSCP subpath — wasm-backed facade via `flora-client-web` `fscp` profile without TS crypto/FSM (web residual; Expo/RN — `flora-client-ffi`, P7-1a); chat-only TS inventory (paths/packages) fixed before removal; transitional production `/messages` (TS, remains until P6-2) rewired to `@flora/client-core` wasm-backed FSCP facade before removing `apps/Web/lib/fscp`/`products/FSCP/ts`; if rewire/E2E fails — chat feature-disable until P6-2 (recorded); mobile Expo/RN FSCP = `flora-client-ffi` native bridge (Expo native module) before `W9d`; no wasm FSCP in Expo/RN; TS FSCP branch forbidden by Rev 21.3; feature-disable; not gated on `W7b2a2` | CI no TS fallback for non-chat; explicit `apps/Web/lib/fscp` + `products/FSCP/ts` absence; import scan; `fscp_fallback_disabled` test; chat-only TS inventory recorded; production `/messages` smoke/E2E on wasm FSCP facade green before removal (chat-only inventory excludes `apps/Web/lib/fscp`/`products/FSCP/ts`); else chat feature-disable evidence; Expo/RN `flora-client-ffi` native-bridge parity green before P6-3a closure; native-adapter legacy fixtures green (closure — P7-1a); bridge ABI additive; no wasm FSCP/wasm UI in Expo/RN; if P7-1a FFI/bridge parity proof fails — stop; ADR exception per §15/P0-D7 only (owner/date; re-entry before W7c); any other failure — stop without exception; no TS FSCP branch; security sign-off (TS crypto/FSM removal) | P6-1, P3-G, P7-1a (или recorded ADR exception per §15) |
| P6-3b | W2c1b-chat (after W7b2a2) | 30-day canary + один релиз после canary exit (chat-only TS inventory from P6-3a present; no FSCP TS crypto/FSM; chat abort — re-unlock + key-backup restore, не живой TS chat fallback); после canary exit и релиза — chat TS removed; sealed vault `profiles`/`meta` wipe after canary exit (scope — только состояние, покрытое key-backup restore; иначе signed data-loss acceptance security + FSCP с owner/date, residual registry, до wipe); `@flora/client-core` FSCP subpath residual until W9d | canary exit/abort — `transition.md` §13; один релиз после canary exit; post-wipe abort — key-backup restore; sealed vault wipe evidence + wipe-scope покрытие key-backup (или accepted data-loss с записью в residual registry); chat-only TS paths recorded in P6-3a; CI `no chat TS fallback` red→green; security sign-off | P6-2, P6-3a |
| P6-4 | W7b2b DOM fragments | composer preview/collages; media hardening; DOM-to-image share export (1080×1350) | a11y/keyboard/Playwright; media signed URL; origin-bridge matrix (share/collage paths); composer/collage sanitizer + share-export taint test; security review; share export p95 ≤ 300 ms (`budgets.md` — DOM-to-image share export) | P5-4, P6-2 |
| P6-5 | W7c parity + sunset | committed route list on Rust; Next.js removed для списка; per-route sunset с dual-run evidence; bootstrap telemetry; predictability report; **depends on both `W2c1b-security` and `W2c1b-chat`** | 0 hand-written production TS; one UI substrate evidence (`cargo tree`/workspace deps без второго UI framework); per-route Next.js absence probe (no `apps/Web/app/<route>`, Next.js entry/dependency removed, route served by Rust shell); W2c1b-security exception re-entry closed (if exception was used — `products/FSCP/ts`/`apps/Web/lib/fscp` absence re-checked at W7c; no open exception); asset/a11y/IME/SEO parity; no chat residual; no shell-origin chat keys; unbootstrapped users — re-unlock + key-backup restore; W7c gate ≤ baseline × 1.10 (time-to-change; metric P0-B2 — human-only wait-state per §13); per-route closure matrix (`committed-routes.md` row → route group → dual-run/evidence; no route dropped); defect/regression rate report; residual registry без открытых P1/P2; residual-topology acceptance signed (security + web + product); W0a item 4 closed/waived (P0-D9) before W7c | P6-2, P6-3a, P6-3b, P6-4 |
| P6-6 | W8 Gov | Gov shell (`apps/Gov` view-layer + `apps/gov-web/server` thin binary) + route list signed at start (floor = current `apps/Gov` route inventory, source `apps/Gov/app/**/page.tsx`; no route dropped); writes only `apps/Gov` + `apps/gov-web/server` + Gov i18n keys; shared `design/*.json`/`flora-ui` changes via sequential patch + integration gate | HTTP-conformance; Lighthouse; a11y/IME/SEO/no-JS; signed route list covers inventory floor, no route dropped; no-JS auth (proactive refresh before POST, no replay after 401); security review (no-JS auth/cookies/CSRF/refresh-replay); Gov thin-binary smoke + per-app server gates; 0 TS; no parallel design-SoT writes | P5-4, P4-4, P4-1b |

**Порядок:** P6-1 → P6-2 → P6-3b; P7-1a — early slice, owner P6 (§2.1), после P3 exit; P6-3a — после P6-1, fallback window и P7-1a, независимо от P6-2; P6-4 после P6-2 (chat route group, sequential patch); P6-5 после P6-2/P6-3a/P6-3b/P6-4; P6-6 после P5-4, P4-4 и P4-1b, параллельно P6-1…P6-5.

**Exit gate P6:** committed route list (Tier 1 + chat) — 0 hand-written production TS; один Rust UI substrate в production (второй framework отсутствует); Next.js shell removed для списка; `W2c1b-security` и `W2c1b-chat` закрыты; `W2c1b-security` exception re-entry closed (or no exception; `products/FSCP/ts`/`apps/Web/lib/fscp` absent); Gov route list — 0 TS; cache/navigation budget green (chat route group); security sign-off P6-2/P6-3a/P6-3b/P6-4/P6-6/P7-1a (P7-1a — или recorded ADR exception per §15); P7-1a FFI/bridge early slice green (or recorded ADR exception per §15; re-entry closed before W7c); `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run ci`; `validate-architecture-rust.ps1`; `cargo deny check`; residual Tier 2 non-chat/Tier 3 — Next.js upstream за Rust shell.

## 10. Phase 7 — Mobile

**P7-1a** — early W9a slice, owner P6 (§2.1/§9); P7-1 depends on it.

| ID | Задача | Deliverable | Проверка | Depends |
| --- | --- | --- | --- | --- |
| P7-1 | W9a — DPoP + Mobile route list + rollout policy | preview-only `fscp-mobile-ffi` retirement target W9e; **DPoP: per-device non-exportable key в OS secure store (Android Keystore/StrongBox, iOS Secure Enclave), proof `htm`/`htu`/`iat`/`jti`/`ath`, `jti` replay cache per `jkt` (TTL ≥2× window; per-instance in-memory `flora-auth` cache; sticky-by-`jkt` ingress routing when >1 instance, owner infrastructure; Redis на native hot path не вводится; cache loss/failover behavior recorded; no second store), refresh family bound to `jkt`; server-side verifier (`flora-auth`) + `flora-api` public-route enforcement; verifier port/DTO in `flora-auth-contracts`, `flora-api` middleware wiring; verifier owner security + architect (flora-auth/flora-api); gate owner security + Mobile lead; after DPoP gate, plain Bearer rejected for native public requests; before gate, legacy native Bearer allowed with rate-limit**; Mobile route list fixed/signed at W9a start (`committed-routes.md`, Mobile section created and signed; floor = current `apps/Mobile` route inventory + W9c1/W9c2/W9c3 groups auth/tabs, messages/chat, feed/profile/settings; no route dropped); i18n ICU MF1 (codegen scaffold — P4-1a); min supported app version + feature/route kill switch + forced update policy; staged rollout/crash-free gate plan | DPoP proof/binding/replay-cache topology/failure-mode tests, sticky-by-jkt/failover replay test, post-gate plain Bearer rejection test; `cargo test -p flora-auth -p flora-api` server-side verifier tests; `flora-auth-contracts` verifier port + `flora-api` middleware boundary/import test; replay-cache fail-closed/degradation test; min-version/kill-switch/forced-update policy recorded; staged rollout/crash-free gate plan; `fscp-mobile-ffi` preview-symbol inventory; legacy-state-migration §3 fixtures on native adapter — regression-check (closure — P7-1a); Mobile route-list section + signatures; signed route list covers inventory floor, no route dropped; no wasm UI; i18n keys/plural parity | P7-1a, P4-1a |
| P7-2 | W9b native modules | camera/push/audio/files/APK plugins; Kotlin/Swift glue; push token registration/rotation, deep-link validation, payload allowlist (ids/type, no plaintext); Expo-обёртки для мигрированных модулей заменены | module tests; permissions/background; glue budget; push/deep-link contract tests; Expo-wrapper absence: import/scan без Expo-обёрток для мигрированных модулей | P7-1 |
| P7-3 | W9c1 M1 | Native auth/tabs: Compose + SwiftUI; `apps/Mobile/android`/`ios`; **internal/TestFlight-only до закрытия DPoP token binding gate** | device shell + 2–3 screens; VoiceOver/TalkBack (human-only per §13); IME/selection/focus/RTL/zoom; cold start; crash-free; DPoP gate evidence (record owner/date); production auth — только после gate | P7-2, P4-1b, P0-D6 |
| P7-3b | M1 gate | M1 signed + evidence (device shell, a11y/IME/selection/focus/RTL/zoom, cold start, crash-free, DPoP gate closed (gate record owner/date), i18n parity per P4-1b; i18n signed review — human-only per §13; min supported version/kill switch/forced update policy) | подписи architect + product owner + security | P7-3 |
| P7-4 | W9c2/W9c3 M2 | Native messages/feed/profile/settings; enable `chat` feature in `flora-client-ffi`/bridge (ABI additive); **W9c2 blocked until DPoP gate closed**; native media sign consumer | parity matrix; E2E FSCP; chat feature smoke; native media sign; a11y/IME; security review (chat feature/FFI bridge surface); DPoP gate evidence | P7-3b, P3-5, P4-4, P4-1b |
| P7-4b | M2 gate | M2 signed + evidence (parity matrix, E2E FSCP, native media sign, a11y/IME, INP/startup/memory/app size) | подписи architect + product owner | P7-4 |
| P7-5 | W9d Expo cutover | Expo/RN removed; store packaging | no TS/Expo residual; import-scan: no `@flora/design`/`@flora/client-core`; device a11y/IME; mobile perf budgets (`budgets.md` — Mobile native UI: cold start ≤2.5 s / first interactive ≤3.0 s / INP p75 ≤200 ms / memory ≤200 MB / host glue ≤500 строк / ≤30 KB); staged rollout + crash-free gate — human-only wait-state per §13 (not agent DoD); min supported version/kill switch evidence; store review | P7-4b |
| P7-6 | W9e TS removal | `@flora/client-core`, `products/FRC/ts`, `packages/flora-design`, `fscp-mobile-ffi` crate/artifacts, tests/configs; `products/fgce/bindings/ts` — existing generated; remove at W9e only when no supported consumer; «supported» фиксируется named sign-off (security + web + product, owner/date) в residual registry; supported-consumer record = named ADR/product + consumer inventory entry (path/package/owner/date); sign-off verifies the record; иначе deferred residual с owner/date; no new Desktop work; verify `products/FSCP/ts` already removed at `W2c1b-security` | empty allowlist или split/deferred с owner/date и записанным supported residual consumer + named sign-off security + web + product; supported-consumer record present; Mobile per-route closure matrix vs `committed-routes.md` Mobile section; `products/FSCP/ts` absent; `fscp-mobile-ffi` absent; `products/fgce/bindings/ts` в generated-списке или deferred residual с owner/date; no chat residual; residual registry closed; CI no new hand-written TS | P7-5, P6-5, P6-6 |

**Exit gate P7:** Mobile committed route list на native UI + Rust core; no TS/Expo при отсутствии supported residual consumer (`W9e`; «supported» — named sign-off security + web + product); residual registry; M1 signed; M2 signed; store review; **DPoP gate closed before W9c1 production**; security sign-off P7-1/P7-2/P7-4 (P7-1a — P6 exit); Mobile cross-build gates (Android/iOS FFI, Gradle/Xcode); `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run ci`; `validate-architecture-rust.ps1` + `cargo deny check` зелёные; `W9e` при отсутствии supported residual consumer.

## 11. Desktop — reserved (не фаза)

**Desktop shell не разрабатывается.** `apps/social-desktop`/`apps/gov-desktop` — README-only; `apps/_shared/desktop`, `libs/ui-contracts`, `libs/fgui`, `libs/fgm`, `libs/fgfx`, `libs/fgt`, `libs/a11y` не создаются; `W3/W4/W5a/W5b/W6` не планируются и не оцениваются как текущие волны.

Сохраняются только швы: FGCE engine/bindings существуют; `libs/view-id`/`libs/render-contracts` используются web Stage 2B; `desktop-track.md` — future reference; `products/fgce/bindings/ts` — existing generated bindings, W9e conditional only when no supported consumer.

**Запуск:** new ADR after `W7c`/`W9e`, с named продуктом/сценарием, capacity, design partner, security/a11y review и отдельными оценками. До этого любые Desktop-крейты/волны — нарушение INV-31. В этом плане **нет P8, Desktop-задач и Desktop-exit gate**.

### 11.1. Rename-wave — out of scope

Слот rename-волны — **после `W9e`, вне target rev 21.3**; mid-wave rename запрещён; rename-задач в этом плане нет; запуск — отдельная задача после program exit (owner architect + web). P5-3/P6-1 не зависят от rename.

## 12. Critical path и параллелизм

```mermaid
flowchart TB
    P0[P0 W0a closure] --> P1[P1 W0b scaffolds]
    P1 --> P2S[P2S Stage 1]
    P1 --> P2F[P2F W1a/W1b parity]
    P2S --> P3[P3 Stage 2A]
    P2F --> P3
    P3 --> P3G[P3-G W2c2 production gate]
    P3 --> P4A[P4-1a W6b scaffold]
    P4A --> P4A2[P4-1b W6b full]
    P3G --> P4B[P4-2a…P4-4 shell/SSR/media]
    P4A --> P50[P5-0 G1/G2 metrics]
    P4B --> P50
    P50 --> P5[P5 G1/G2]
    P50 --> P51
    P4A --> P5
    P4B --> P5
    P51[P5-1 W7b1-ssr] --> P5
    P4A --> P51
    P4B --> P51
    P51 --> P4A2
    P4A2 --> P6[P6 Stage 2B rollout]
    P5 --> P6
    P6 --> P6C[P6-2 W7b2a2 chat]
    P6 --> P6S[P6-3a W2c1b-security]
    P6C --> P6H[P6-3b W2c1b-chat]
    P6C --> P64[P6-4 DOM fragments]
    P64 --> P6W[P6-5 W7c]
    P6S --> P6W
    P6H --> P6W
    P3 --> P7[P7 Mobile]
    P3 --> P71A[P7-1a W9a FFI early]
    P71A --> P6S
    P71A --> P7
    P7 --> P7E[P7 W9e]
```

**Критический путь (частичная цепочка):** P0 → P1 → W1a → W1b → W2c1a → W2c2 gate (P3-G) → P4-2a → P4-2b → P4-3 → G1 → G2 → W7b2a1 → W7b2a2 → W2c1b-chat → W7c → W9e; P4-4 — параллельная ветка от P4-3, join на P6-2 (P5 от P4-4 не зависит); `W2c1b-security` идёт после fallback window (P6-1/P3-G) и до W7c, не гейтится W7b2a2; P7-1a (ранний срез W9a, owner P6, §2.1; после P3 exit; P4-1a требуется для P7-1, не для P7-1a) → P6-3a; W7c зависит от P6-3a и P6-3b; P4-1a завершается до P4-2a (P4-2a Depends: P4-1a) и идёт параллельно P3-G после exit P3; P4-2b…P4-4 — после P4-2a; full-route-group spike P4-1b — после P5-1 (`P5-1 → P4-1b`), то есть не параллельно P4-3/P4-4; P4-1b — до P6-1. Внешние wait-states: Redis HA — до P4-2b; media-origin provisioning — до P4-4; messaging-origin provisioning — до P6-2. Полный граф — mermaid выше и таблицы зависимостей; цепочка не отменяет W2a1s/W2a1/W2a2/W2b2/W2d, от которых зависят W2c2/P3-G/P4/W7b2a2.

**Параллельные потоки:**

| Поток | Стартует после | Идёт параллельно | Риск пересечения |
| --- | --- | --- | --- |
| Stage 1 | P1 | FSCP parity | низкий: разные крейты, кроме `fscp-core` — sequential patch + integration gate |
| W2d domain | W2a2 + W2c2 | внутри P3 до exit P3-5; не параллелится со Stage 2B (P4-1a после P3; P4-2a после P3-G) | `flora-client-chat`/`flora-client` — координировать writes |
| Stage 2B | P3 (P4-1a) / P3-G (P4-2a) | Mobile W9a | design tokens, shell, `flora-client`; `tools/architecture.toml`/§10.1/status-matrix — sequential patch + integration gate |
| W2c1b-security | P6-1 + fallback window + P7-1a (или recorded ADR exception per §15) + P3-G | P6-2 | `apps/Web/lib/fscp`, `products/FSCP/ts`, `@flora/client-core` FSCP subpath; P6-3b — после P6-3a и P6-2 |
| Mobile | P3 exit (P7-1a); P4-1a — для P7-1 | Stage 2B | bridge/`flora-client`; **P7-1a — ранний срез W9a, owner P6, для P6-3a; P7-1 — после P7-1a**; design tokens: P4-1b producer, Mobile consumer с P7-3; W9e ждёт W7c/W8; DPoP gate before W9c1 production |

**Правило разделения:** один поток — один набор крейтов/файлов; общий крейт меняется только через sequential patch + integration gate; общие `tools/architecture.toml` и generated §10.1/status-matrix — тоже sequential patch + integration gate.

## 13. Review и verification protocol

| Роль | Ответственность |
| --- | --- |
| Implementer | код, тесты, локальные gates, evidence |
| Independent reviewer | свежий проход по diff: цель, границы, тесты, отсутствие fitted/deleted tests |
| Integrator | merge-order, конфликты, прогон общих gates; residual registry owner |
| Security reviewer | crypto/state/media/auth/upstream trust/DPoP/form token |
| Perf/CI owner | baseline, бюджеты, CI jobs |
| Product owner | G2 product-value metric/threshold; подпись G2 |
| Architect | ADR/gates, финальная приёмка фазы |

**Review-owner:** на задачу/волну фиксируется в execution plan record (item 25); §13 задаёт роли, таблицы §3–§11 — deliverable/DoD/deps. До старта P1 mapping `task ID → review-owner` обязателен; запись без per-task mapping не закрывает P0-E1.

**Цикл задачи:**

1. Implementer пишет код и тесты; локальные gates зелёные.
2. Independent reviewer проверяет diff и evidence; замечания — в task log.
3. Integrator прогоняет общие gates; фиксирует результат.
4. Security reviewer подключается на P0-D, P0-D10/D11, P2-S1, P2-S3, P2-F, P3-1/P3-2/P3-3/P3-4/P3-5/P3-6/P3-7, P3-G, P4-2a/P4-2b/P4-3/P4-4, P6-2/P6-3a/P6-3b/P6-4/P6-6, P7-1a/P7-1/P7-2/P7-3/P7-4; exit gates P2/P3/P4/P6/P7 включают security sign-off.
5. Задача закрывается только с evidence: команда, вывод, hash отчёта, для UI — скриншот/Playwright.

**Human-only (не DoD агента):** именные подписи W0a; подписи G1/G2 (product owner + architect); M1/M2 gate sign-off; route-list sign-off (Web Tier 1, Gov W8, Mobile W9a); residual-topology acceptance (security + web + product); **W9e supported residual consumer (security + web + product; owner/date)**; **DPoP gate** (owner security + Mobile lead; date; evidence = P7-1 DPoP topology/failure-mode tests + gate record); **P6-3b sealed vault wipe data-loss acceptance** (security + FSCP; owner/date; residual registry); W2c1b-chat 30-day canary exit (wait-state, owner/date); P3-G staged canary 1% → 10% → 50% → 100% (wait-state, owner/date; FSCP + security); **P3-G restore drill (обязателен) + read-only export/downgrade or signed data-loss acceptance (только data-loss; owner FSCP + security; owner/date)**; screen-reader smoke G1/G2; device a11y/IME M1/M2; store review W9d; Redis HA provisioning (owner infrastructure + security; wait-state, owner/date; **before P4-2b**); messaging origin provisioning (DNS/TLS/cookie domain/origin allowlist; owner web + infrastructure; wait-state, owner/date; **before P6-2**); **media-origin provisioning (DNS/TLS/origin allowlist; owner web + infrastructure; wait-state, owner/date; before P4-4)**; i18n signed review (web + mobile + design); W7c time-to-change/defect-rate measurement (wait-state, owner/date); W9d staged rollout/crash-free evidence (wait-state, owner/date).

**Запрещено:** ослаблять тесты ради зелёного; удалять проверки без замены; отмечать `done` без прогона; выдавать proposed ADR за accepted; писать `W2c1b` без суффикса в execution-задачах.

## 14. Первые 10 действий

| # | Действие | Владелец | Выход |
| --- | --- | --- | --- |
| 1 | Freeze baseline commit + environment | perf/CI | шапка отчёта |
| 2 | Прогнать current-stack baseline | perf/CI | строки 1–3, 12, 14–15, 17–18, 20–21, 29; TS 19/28 |
| 3 | Заполнить `N/A (new artifact)` rows | perf/CI + owners | строки 4–11, 13, 16, 22–27 |
| 4 | Зафиксировать absolute строк 12/13/27 | web lead | числа + подпись |
| 5 | Подготовить записи ADR-10/ADR-04 | architect + security + web | draft decision entries |
| 6 | Подготовить sign-off таблицы + key-backup RPO/restore drill | FSCP + client + security + media | таблицы; P0-B6 |
| 7 | Ratify items 12, 22, 35–43 (including choices 40–43 and ADR-23 status) | architect + security + mobile lead | записи с owner/date |
| 8 | Зафиксировать P0-D10/P0-D11 (form trust, form-token contract) | security + web | decision records; tests plan |
| 9 | Сверить execution plan record (item 25) с планом; зафиксировать review owners; включить `doc-lint` numeric/cross-doc | architect + CI | agent waves/review/verification |
| 10 | Подготовить `artifacts/contracts` + `apps/_shared` plan | web + architect | первый коммит W0b готов |

Шаги 1–10 — старт P0; P0 exit gate — после закрытия P0-D3 (ADR-09, 11–15), P0-D4 (named signatures; item 4 residual tracked by P0-D9), P0-E2/E3/E4, P0-B6 и остальных пунктов §3; затем P1.

## 15. Re-plan triggers

| Триггер | Реакция |
| --- | --- |
| ADR-10 не accepted | production chat не стартует; waiver запрещён; re-plan chat/W7b2a2 |
| ADR-04 не accepted/waived | W6b не стартует; design-SoT re-plan |
| Dioxus activation без recorded spike decision | W6b/W7b1 не стартуют; framework re-plan; Leptos primary остаётся |
| Baseline > absolute | блокер с планом; waiver запрещён |
| Framework spike hard fail | Dioxus only explicit decision (ADR-23); иначе remediation |
| DPoP gate не закрыт | W9c1 production не стартует; W9c1 — internal/TestFlight; W9c2 blocked |
| Form trust model не решён (P0-D10) | W7a1 не стартует; re-plan form rendering/allowlist |
| Form-token contract не закрыт (P0-D11) | W7a1 не стартует; re-plan idempotency/cache/rate-limit |
| Shadow import mismatch | стоп W2c1a; re-unlock + key-backup restore; re-plan |
| P3-G production gate fail | production write/wipe остаются выключенными; W2c1b-security/W2c1b-chat/W7b2a2 re-plan |
| G1/G2 fail 2 cycles | продуктовое решение: framework/design/route-list cut/stop |
| W2c1b-security fail | W7c не стартует; TS fallback для non-chat остаётся; re-plan |
| P7-1a FFI/bridge parity fail | P6-3a не стартует, кроме recorded ADR exception (owner/date; re-entry до W7c); Expo FSCP re-plan |
| W2c1b-chat canary fail | W7c не стартует; chat TS fallback остаётся; re-plan |
| M1/M2 fail | capped remediation; смена host/framework; не возврат к native UI |
| Route-list cut | rebaseline `estimates.md`/`budgets.md`; обновить committed routes |
| Новый ADR меняет scope | P0-P7 re-plan; status-matrix update |
| Desktop request до W7c/W9e | отказ; future ADR только после W7c/W9e |
| Mid-wave rename request | отказ; слот rename-волны — после `W9e`, вне target rev 21.3; отдельная задача после program exit |

## 16. Traceability

| Фаза | Волны | Нормативная карта | Детали | Skills |
| --- | --- | --- | --- | --- |
| P0 | W0a | §0.3/§0.7, W0a record | `budgets.md`, `baseline-capture.md`, `pre-execution-decisions.md` | — |
| P1 | W0b | §8.1/§10.1, `architecture.md` §2.3 | `transition.md` §11 | `/flora-fscp-e2e` (bridge_ticket/SSE envelope) |
| P2 | W2a1s/W2a1/W2b1, W1a/W1b | §5/§8.2/§9.2 | `transition.md` §11; `architecture.md` §2.3/§6.0 (P2-S1 route partition) | `/flora-fscp-e2e` (W1) |
| P3 | W2a2/W2b2/W2c1a/W2c2/W2d | §8.2/§8.3 | `client-state-envelope.md`, `legacy-state-migration.md`; P3-G production gate | `/flora-fscp-e2e` |
| P4 | W6b (P4-1a/P4-1b)/W7a1–W7a3 | §9.2, §10.1 | `signed-urls.md`, `stage2b-rust-ui.md`; `AGENTS.md`, `architecture.md` §2.3/§6.0 | `/apps-web-grid-placement`; `/apps-web-messages-chat` для chat; `/flora-fscp-e2e` (bridge ticket/SSE/epoch-check) |
| P5 | W7b1-ssr/W7b1-hydrated | §7.2, §9.2 | `stage2b-rust-ui.md` §1.1, `budgets.md` | `/apps-web-grid-placement` |
| P6 | W7b2a1/W7b2a2/W2c1b-security/W2c1b-chat/W7b2b/W7c/W8/W9a-early (`P7-1a`) | §7.5/§9.2/§14 | `committed-routes.md`, `signed-urls.md` | `/apps-web-messages-chat`, `/apps-web-grid-placement`, `/flora-fscp-e2e`, `apps/Mobile/AGENTS.md` (P7-1a) |
| P7 | W9a–W9e | §7.2, ADR-22 | `apps/Mobile/AGENTS.md`, `signed-urls.md` §4.1 | `/flora-fscp-e2e`, `/apps-web-messages-chat` |
| Desktop future | W3/W5a/W5b1/W4/W6, W5b2 conditional — **не план** | §4, ADR-22/ADR-17 | `desktop-track.md` (future reference) | — |

## 17. Program exit checklist

- [ ] W0a record: item 4 closed/waived (tracking — P0-D9); остальные items closed/waived или residual/deferred с owner/date (ADR-10 — только accepted; ADR-23 accepted; choices 40–43 recorded; P0-D13 fallback window/date).
- [ ] Stage 1: `/feed` + `/login` на generated contracts и BFF; auth adversarial suite зелёный.
- [ ] Stage 2A: code SoT Rust; TS fallback; shadow import; production gate `W2c2` (P3-G) пройден; production write/legacy wipe — только после P3-G; RPO/restore drill и `wrap_aead`/`wrap_nonce` закрыты; W2d domain mirrors closed (FEP/FPP/FRC vectors, `flora-client-chat` tests, no TS duplicate, `/flora-fscp-e2e`).
- [ ] `W2c1b-security`: non-chat TS crypto/FSM removed; `products/FSCP/ts` removed (безусловно; или recorded ADR exception с owner/date только по триггеру P7-1a proof-fail — re-entry до `W7c`, §15); `apps/Web/lib/fscp` removed; chat-only TS inventory recorded; not gated on `W7b2a2`; **requires P7-1a early `flora-client-ffi`/bridge for Expo/RN** (или recorded ADR exception per §15; re-entry closed before W7c).
- [ ] `W2c1b-chat`: 30-day canary after `W7b2a2`; chat-only TS inventory from `W2c1b-security`; chat TS removed; sealed vault wipe (или signed data-loss acceptance security + FSCP, owner/date, residual registry — только для uncovered state); `W7c` depends on both.
- [ ] Stage 2B: committed route list (Tier 1 + chat) — 0 hand-written production TS; один Rust UI substrate в production (второй framework отсутствует); per-route closure matrix; Next.js shell removed для списка; service JWT/ReplayStore/form token/upstream kill switch closed; cache/navigation budget green.
- [ ] Gov: W8 route list — 0 TS (signed list floor = current `apps/Gov` route inventory; no route dropped).
- [ ] Mobile: committed route list на Rust (signed list floor = current `apps/Mobile` route inventory + W9c1/W9c2/W9c3 groups; no route dropped); per-route closure matrix; no TS/Expo при отсутствии supported residual consumer (`W9e`; «supported» — named sign-off security + web + product); residual registry; store review; **DPoP gate closed before W9c1 production**; **P7-1a early `flora-client-ffi`/bridge parity (Expo FSCP, owner P6) before P6-3a** (или recorded ADR exception per §15); i18n parity; i18n signed review; min supported version/kill switch/forced update/staged rollout evidence.
- [ ] Desktop: не фаза; Desktop-крейты/волны не создаются; `products/fgce/bindings/ts` — existing generated, W9e conditional; запуск — future ADR after W7c/W9e.
- [ ] Residual Tier 2 non-chat/Tier 3 — Next.js upstream за Rust shell, вне DoD; signed acceptance (security + web + product) recorded.
- [ ] Все гейты G1/G2/M1/M2 signed; бюджеты зелёные; committed route list — empty TS allowlist; для остального — residual registry без открытых P1/P2 (открытые P3-остатки перечислены с owner/date); `doc-lint` numeric/cross-doc зелёный.

## Model routing

**Дата маршрутизации:** 2026-11-16. **Источник slugs:** Zed Agent, `list_agents_and_models` (native). Семейств opus/sonnet/haiku/fable/gpt-sol в окружении нет; замены: opus → `opencode/go/qwen3.8-max`, sonnet → `opencode/go/deepseek-v4-pro`, haiku → `opencode/go/claude-haiku-5-5`, gemini → `opencode/go/gemini-4-argon`. Thinking level раннером субагентов не экспонируется — колонка фиксирует целевой уровень для перезапуска на раннере, который его поддерживает.

**Область:** маршрутизируется только текущий разблокированный срез P0 (P0-E5, P0-E6, P0-E1, P0-B3; wave 2 — P0-D7a, P0-D7b, P0-E4). P1+ не маршрутизируется: entry gate P0 decision-side exit открыт (W0a §4 named signatures pending; item 30 ADR-09/10/11–15 — `proposed`; item 33 baseline rows 1–29 пусты; item 34 нормативные sign-off; item 39 Next.js SLA). Каждая следующая фаза маршрутизируется при закрытии её entry gate.

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | Orchestrator — P0 executable slice | plan file + log + gates | — | — | `deepseek-flash-free` | medium | Free-тир; и оркестратор, и все части — free по директиве пользователя 2026-11-16 |
| 1 | P0-E5 `tools/architecture.toml` | `tools/**` (new) | — | 1 | `deepseek-flash-free` | medium | Free-тир; бриф замораживает секции и инварианты; гейт — TOML-парсинг + структурная сверка с `cargo metadata` |
| 2 | P0-E6 Scaffold plan | `documents/plan/w0b-scaffold-plan.md` (new) | 1 (schema keys зафиксированы в брифе) | 1 | `deepseek-flash-free` | medium | Закрыто в wave 1 до директивы; повтор не требуется |
| 3 | P0-E1 Execution plan record | `documents/plan/execution-record.md` (new) | — | 1 | `deepseek-flash-free` | medium | Закрыто в wave 1 до директивы; повтор не требуется |
| 4 | P0-B3 Baseline new-artifact rows | `documents/perf/baseline-capture.md` | — | 1 | `deepseek-flash-free` | low | Закрыто в wave 1 до директивы; повтор не требуется |
| 5 | P0-D7a Source-doc sync — plan/architecture set | `next-architecture.md`, `documents/plan/{committed-routes,transition,pre-execution-decisions,w0a-decision-record}.md`, `architecture.md` | — | 2 | `deepseek-flash-free` | medium | Free-тир; решения записаны (rev 21.3), нужен точный перенос формулировок; гейт — doc-lint + contradiction scan |
| 6 | P0-D7b Source-doc sync — security/UI set | `documents/plan/stage2b-rust-ui.md`, `documents/security/{signed-urls,legacy-state-migration}.md` | — | 2 | `deepseek-flash-free` | medium | Free-тир; нормативная формулировка задана в брифе дословно |
| 7 | P0-E4 CI scope record | `documents/plan/ci-scope.md` (new) | — | 2 | `deepseek-flash-free` | low | Free-тир; записывает jobs/gates по существующим CI; SLA pending P0-D6 |

**Политика стоимости (решение пользователя 2026-11-16):** все части и оркестратор — **только free-тир**, slug `deepseek-flash-free`. Платные модели (`deepseek-v4-pro`, `qwen3.8-max`, `kimi-k3`, `gemini-4-argon`, `claude-haiku-*`) в маршруте не используются. Эскалация на платную модель — только отдельным решением пользователя, с записью в `## Execution log`.

**Примечание об окружении:** `list_agents_and_models` показывает slug’и вида `opencode/go/*`; free-тир адресуется как `deepseek-flash-free` (подтверждено пользователем 2026-11-16). Если раннер отклонит slug, часть выполняется в основном треде — модель треда и есть free DeepSeek Flash.

**Бюджет:** весь срез — на free-тире; платных запусков нет. Историческая справка: wave 1 выполнен до директивы на платных моделях (`deepseek-v4-pro`, `kimi-k3`, `claude-haiku-5-5`); результат принят, повтор не требуется.

### P1 routing — 2026-11-16 (директива пользователя)

**Область:** P1-1…P1-10 (W0b scaffold). Секция выше маршрутизировала только P0-срез; P1 маршрутизируется здесь по прямой директиве пользователя. Entry-gate P0 остаётся формально открытым — waiver записан в `## Execution log`, P1 не меняет production behavior.

**Модель субагентов:** primary `teamorouter/deepseek-flash-free` (free DeepSeek V4.1 Flash); fallback 1 `opencode/go/deepseek-v4.1-flash` (Opencode, приоритет провайдера); fallback 2 `teamorouter/deepseek-flash`. Все — 4.1 Flash. Thinking: medium для Rust/codegen/validator, low для docs-only. Эскалация на иную модель — только отдельным решением пользователя с записью в журнале.

| # | Part | Scope | Depends on | Wave | Model | Thinking | Rationale |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | Orchestrator — P1 | plan file + log + gates | — | — | `opencode/go/deepseek-v4.1-flash` | medium | Основной тред; free-тир для сабагентов по директиве |
| 1 | P1-9 `apps/_shared` scaffold | `apps/_shared/{server,ui}/**` (new) | — | 1 | `teamorouter/deepseek-flash-free` | medium | Первый коммит P1 по плану; README-only, нулевой риск |
| 2 | P1-1 Contracts schema + codegen | `backend/crates/flora-contracts-schema`, `artifacts/contracts/**`, `fscp-contracts`, `.gitignore`, validator category | P1-9 | 2 | `teamorouter/deepseek-flash-free` | medium | Foundation: схема и checked-in codegen; ошибка здесь дорога всем следующим частям |
| 3 | P1-2 Client contract crates | `products/flora-client/crates/{flora-client-api-contracts,flora-client-request,flora-client-state}`, root `Cargo.toml`, validator adjacency | P1-1 | 3 | `teamorouter/deepseek-flash-free` | medium | Скелеты контрактов Flora.Client; placement проверяется валидатором |
| 4 | P1-3 FSCP crate skeletons | `products/FSCP/crates/fscp-client`, `fscp-crypto`/`fscp-core` skeletons, purity check, root `Cargo.toml` | P1-1, P1-9 | 4 | `teamorouter/deepseek-flash-free` | medium | I/O-free FSM скелет; purity-гейт новый |
| 5 | P1-4 FSCP state crate | `products/flora-client/crates/flora-client-fscp-state`, `FscpState` contract, kind mapping | P1-2, P1-3 | 5 | `teamorouter/deepseek-flash-free` | medium | Persistence-контракт; зависит от обоих предыдущих |
| 6 | P1-6 BFF/shell contracts | `artifacts/contracts/{shell,bff}`, `apps/_shared/server`, `flora-api` test stub | P1-1, P1-9 | 5 | `teamorouter/deepseek-flash-free` | medium | Параллельна P1-4: зоны не пересекаются |
| 7 | P1-5 `flora-client-web` profiles | `products/flora-client/crates/flora-client-web`, feature matrix, root `Cargo.toml` | P1-2, P1-3, P1-4 | 6 | `teamorouter/deepseek-flash-free` | medium | Композиция профилей `core`/`fscp`; no `wasm-entry` |
| 8 | P1-7 Architecture SoT | `tools/architecture.toml`, generator, generated §10.1/status-matrix, drift CI | P0-E5, P1-1…P1-6, P1-9 | 7 | `teamorouter/deepseek-flash-free` | medium | Регистрация всех P1-крейтов; генератор таблиц |
| 9 | P1-8 Validator + TS allowlist | `tools/**`, `.github` red/green fixtures, TS inventory | P1-2…P1-7, P1-9 | 8 | `teamorouter/deepseek-flash-free` | medium | Реализация правил и red/green фикстур |
| 10 | P1-10 CI wiring | `.github/workflows/ci.yml`, job wiring | P1-1…P1-9 | 9 | `teamorouter/deepseek-flash-free` | low | Wiring-only после реализации в P1-8 |

**Правило приёмки:** гейт каждой волны запускает оркестратор; `spawn_agent`-модель фиксируется в журнале. При отказе free-слага — fallback 1, затем fallback 2, с записью подстановки.

### P2 routing — 2026-11-17 (директива пользователя)

**Область:** P2-S1/S2/S3 (Stage 1 product) и P2-F1/F2/F3 (FSCP parity). Entry — exit gate P1 (`c446c5f`). Free-тир недоступен (директива пользователя 2026-11-17); вместо него `opencode/go/*` DeepSeek, приоритет провайдера OpenCode. Thinking level раннером субагентов не экспонируется — колонка фиксирует целевой уровень.

**Ключевой slug:** `opencode/go/deepseek-v4.1-flash`. Security-часть P2-S3 — `opencode/go/deepseek-v4-pro` (Tier A: auth/session/CSRF/CSP; тот же провайдер и семейство, старший вариант). Эскалация иной модели — только отдельным решением пользователя с записью в журнале.

**Разрез P2-S1 на три части** (plan item остаётся один; разрез описан здесь): contracts → server wiring → schema export/fixtures. Причина — «contracts/DTO → per-module implementation → integration» (`/flora-plan-router` §2.2) и разные review-владельцы. P2-F1 разрезан на primitives / RKE+franking / generators; P2-F2 — по группам 25 TS-тестов.

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | Orchestrator — P2 | plan file + log + gates | — | — | `opencode/go/deepseek-v4.1-flash` | medium | 13 parts, 9 waves; основной тред уже на этой модели |
| 1 | P2-S1a Contracts: auth DTO + `FscpEpochCheck` + `media-signing-contracts` | `flora-auth-contracts`, `flora-messaging-contracts`, new `media-signing-contracts`, `artifacts/contracts`, `tools/architecture.toml` registration, root `Cargo.toml` | P1 | 1 | `opencode/go/deepseek-v4.1-flash` | medium | Public inter-module contracts; DTO-форма задана ADR-16/20 и `signed-urls.md` — решение заморожено, нужна точная реализация |
| 2 | P2-S1b Server wiring: epoch primitives + store + routes | `fscp-core` (epoch validation), `flora-messaging` (mapping + миграция), `flora-api` (web internal + native public) | 1 | 2 | `opencode/go/deepseek-v4.1-flash` | medium | Стандартная реализация за замороженными контрактами; store/migration — default «persisted» уже в плане |
| 3 | P2-S1c Schema export + fixtures | `flora-contracts-schema`, `artifacts/contracts`, `contract-parity` fixtures | 1, 2 | 3 | `opencode/go/deepseek-v4.1-flash` | low | Механика: checked-in codegen + fixtures по готовой схеме |
| 4 | P2-S2 `/feed` generated consumer | feed schema, `apps/Web/lib/socialApi.ts`, `packages/flora-client-core` contracts, fixtures | 1, 3 | 4 | `opencode/go/deepseek-v4.1-flash` | medium | Один TS consumer на generated contracts; риск — drift типов, покрывается `contract-parity` |
| 5 | P2-S3 BFF + session security | `apps/Web/lib/{auth,apiClient,authorizedFetch,sessionStore,floraApiProxy}`, `app/api/auth`, `flora-auth`, e2e/fixtures | 4 | 5 | `opencode/go/deepseek-v4-pro` | high | Tier A: cookies/CSRF/CSP, refresh rotation/reuse detection, adversarial suite; цена ошибки — auth-инцидент |
| 6 | P2-F1a1 Crypto primitives | `fscp-crypto` (keys, KDF, AEAD, base64url, AAD; no `fscp-core` writes) | P1-3 | 1 | `opencode/go/deepseek-v4.1-flash` | high | Параллельна S1a по зонам; крипто-инварианты требуют high thinking |
| 7 | P2-F1a2 RKE + franking crypto | `fscp-crypto`, `fscp-core::franking` | 6, 2 | 3 | `opencode/go/deepseek-v4.1-flash` | high | FCS-1 wire/franking; sequential после fscp-core epoch-правки S1b |
| 8 | P2-F1b Rust vector generators + differential | новый generator crate/bin, `documents/test-vectors` regeneration | 6, 7 | 4 | `opencode/go/deepseek-v4.1-flash` | medium | Byte-identical regeneration; механика сверки уже задана Python-генераторами |
| 9 | P2-F2a Wire/envelope/transcript parity | `fscp-client` (canonical, envelope, transcript, golden/KEM/revoked/d2d vectors, web parity) | 8 | 5 | `opencode/go/deepseek-v4.1-flash` | high | Parity-тесты с байтовыми векторами; ошибка ловится тестами |
| 10 | P2-F2b Group/conversation/organizer/preview parity | `fscp-client` | 9 | 6 | `opencode/go/deepseek-v4.1-flash` | high | FSM parity по модулям |
| 11 | P2-F2c Key backup/device recovery/sync/bootstrap/login handoff/unlock parity | `fscp-client` | 10 | 7 | `opencode/go/deepseek-v4.1-flash` | high | Самые объёмные FSM-модули; тесты фиксируют поведение |
| 12 | P2-F2d Franking/resilience parity | `fscp-client` | 11 | 8 | `opencode/go/deepseek-v4.1-flash` | high | Замыкает 25 `*.test.ts` |
| 13 | P2-F3 Parity review prep | review package, vector freeze, known gaps | 12 | 9 | `opencode/go/deepseek-v4.1-flash` | low | Документная подготовка независимого review |

**Бюджет:** 1 часть на `deepseek-v4-pro` (P2-S3, Tier A), 12 частей и оркестратор на `deepseek-v4.1-flash`. Free-тир не используется. Критический путь Stage 1: P2-S1a → S1b → S1c → S2 → S3. Критический путь FSCP: F1a1 → F1a2 → F1b → F2a–d.

**Frozen invariants волны P2-1:** `fscp-core` в волне 1 не пишется (только `fscp-crypto`); `media-signing-contracts` — единственный shared DTO, signing key material в крейт не попадает; `flora-auth-contracts` не получает бизнес-логики и зависимостей на модули; `fscp-crypto` остаётся I/O-free (purity gate); `documents/test-vectors/**` в волне 1 не редактируются.

### P3 routing — 2026-11-19 (директива пользователя)

**Область:** P3-1…P3-7, P3-G (Stage 2A). Entry — exit P2: технические гейты P2 закрыты; `FSCP` transport-остаток закрывается в P3-1, perf-бюджеты FSCP — human/CI-only ([`fscp-perf-protocol.md`](fscp-perf-protocol.md) §5), security sign-off — human; порядок «после закрытия блокеров → к P3» зафиксирован в [`p2-exit-checklist.md`](p2-exit-checklist.md) §4.

**Модель субагентов (директива 2026-11-17, продлена):** primary `teamorouter/deepseek-flash` (DeepSeek V4.1 Flash); Tier A (crypto/state/security/concurrency) — `opencode/go/deepseek-v4-pro` (старший DeepSeek, тот же порядок, что P2-S3); fallback `opencode/go/deepseek-v4.1-flash`. Thinking level раннером субагентов не экспонируется — колонка фиксирует целевой уровень.

**Разрез P3-1:** crate+ports+residual-flora-client (закрывает P2-блокер 2) → web cutover (`apiClient`/`authorizedFetch`/`realtimeApi`) + wasm `core` + rollback.

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | Orchestrator — P3 | plan file + log + gates | — | — | `opencode/go/deepseek-v4.1-flash` | medium | 16 частей, ~6 волн; основной тред — DeepSeek V4.1 Flash; реконсиляция diff'ов Stage 2A |
| 1 | P3-1a `flora-client` transport core | `products/flora-client/crates/flora-client/**` (new), root `Cargo.toml`, `tools/architecture.toml` (`[[crate]]` row) | P2-S2 | 1 | `teamorouter/deepseek-flash` | high | §8.1 нормативно: core без FSCP — SSE/backoff/telemetry + I/O-free traits; mid-модель + high под §8.1-инварианты |
| 2 | P3-3 W2c1a code SoT + shadow import | `flora-client-web` (feature `fscp`), `apps/Web/lib/fscp`, `packages/flora-client-core`, shadow-namespace, rollback-flag | P2-F3 | 2 | `opencode/go/deepseek-v4-pro` | high | Tier A: cutover crypto/FSM SoT, wasm-бюджет `fscp`, shadow import, rollback — цена ошибки высокая |
| 3 | P3-1b transport cutover + `core` wasm + rollback | `apps/Web/lib/{apiClient,authorizedFetch,realtimeApi}`, `flora-client-web` (feature `core`) | 1 | 3 | `teamorouter/deepseek-flash` | high | Consumer wiring + wasm `core` поверх готового crate |
| 4 | P3-2 W2b2 auth/session state | `flora-client` auth/session/2FA, `apps/Web/lib/{auth,sessionStore}`, `TokenStore`/`SessionTransport` | 3 | 4 | `opencode/go/deepseek-v4-pro` | high | Tier A: auth/session/2FA state, secure-store, rollback — auth-инцидент |
| 5 | P3-7 epoch check integration | `flora-client` consumer, shell route `/api/fscp/epoch-check` | 1, P2-S1, P2-S3 | 3 | `teamorouter/deepseek-flash` | medium | Стандартная интеграция замороженного `W2a1s`-контракта |
| 6 | P3-5 W2d domain mirrors | `flora-client-chat`, `flora-economy-wasm`, `fpp-core`, `frc-i-wasm` | 1, 7 | 6 | `opencode/go/deepseek-v4-pro` | medium | Contract/version parity FEP/FPP/FRC + wasm builds; Tier A из-за wasm/versions |
| 7 | P3-4 W2c2 storage/keyring | `flora-client-state`, `flora-client` writer, `wrap_aead`/`wrap_nonce`, CI `client-state` | 2, 1, 3, 5 | 5 | `opencode/go/deepseek-v4-pro` | high | Tier A: keyring/meta MAC/rotation/wrap-nonce-uniqueness/1M-writes boundaries |
| 8 | P3-6 legacy migration abort/rollback | rollback/abort matrix, CI `fscp-legacy-import` | 2, 7 | 6 | `teamorouter/deepseek-flash` | medium | Механика abort/rollback-матрицы и CI job |
| 9 | P3-G W2c2 production gate | evidence/drill/canary | 7, 6, 8, 5, P0-B6 | post-exit | — | — | Human-only wait-state (RPO/restore drill, staged canary, security sign-off) — не агентский DoD |

**Бюджет:** 1 часть на `teamorouter/deepseek-flash` + 4 части на `opencode/go/deepseek-v4-pro` (Tier A: P3-2/P3-3/P3-4/P3-5) + оркестратор на `opencode/go/deepseek-v4.1-flash`; P3-G — human-only. Критический путь: P3-1a → P3-1b → P3-2 → P3-4 → P3-6 → P3-G; P3-3 — параллельная ветка от P2-F3, join на P3-4. Эскалация иной модели — только отдельным решением пользователя с записью в журнале.

**Открытое архитектурное решение (не блокирует P3-1):** [`p3-transport-plan.md`](p3-transport-plan.md) размещает FSCP-оркестрацию (`bootstrap`/`syncOnLogin`/`E2eApi`/`KeyStorage`) в `flora-client`, но §8.1 ([`next-architecture.md`](../../next-architecture.md), стр. 655 и 685) это запрещает: `flora-client` — core без FSCP («Без FSCP и доменных kernels»; FSCP — только у `flora-client-fscp-state`, `flora-client-chat`, `fscp`-профиля `flora-client-web`, `flora-client-ffi` feature `chat`). Это вопрос 4 из [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §6. Требуется решение пользователя/архитектора: отдельный крейт `flora-client-fscp` (новый `[[crate]]` + adjacency) / `flora-client-chat` / иное. До решения transport-residual P2-F2 не закрывается; P3-1 (transport core) от него не зависит.

**Frozen invariants P3 (для брифов):** `fscp-client`/`fscp-crypto`/`fscp-core` остаются I/O-free (purity 0); production write/legacy wipe выключены до P3-G; `flora-client` видит другие модули только через `*-contracts` (никаких Social-internals); `documents/test-vectors/**` и `artifacts/contract-fixtures/**` не редактируются вручную; публичный HTTP-контракт и схема БД не меняются; TS fallback-путь жив до cutover.

## Execution log

Append-only. Формат строки: `wave | part | model | subagent | status | gate | note`.

### Baseline — 2026-11-16, до первой волны

- commit `2563e7e` (branch `arch`), рабочее дерево чистое; Rust workspace — 53 крейта.
- `pwsh ./tools/validate-architecture-rust.ps1` → pass (53 crates).
- `node tools/doc-lint.mjs` → pass (104 markdown files, 0 broken links, 32 allowlisted legacy FIRA links).
- `cargo fmt --all --check` → pass. `python -c "import tomllib"` → 3.12.10 (TOML-гейт доступен).
- Pre-existing state: `apps/_shared`, `libs/`, `tools/architecture.toml`, `artifacts/contracts` отсутствуют; `documents/perf/baseline-capture.md` — template, строки 1–32 пусты.
- **P0 decision-side exit открыт (human-only):** W0a §4 architect/security named signatures pending; item 30 ADR-09/10/11–15 — `proposed`; item 33 baseline rows 1–29 не измерены; item 34 нормативные sign-off; item 39 Next.js SLA. `P1` не стартует до их закрытия.
- Оркестратор: `opencode/go/deepseek-v4.1-flash` (light) — достаточно для docs/scaffold-среза; для P1+ Rust-волн сессию перезапустить на `opencode/go/qwen3.8-max`.

### Wave 1 — 2026-11-16

- `1 | P0-E5 | qwen3.8-max | — | canceled | — | запуск отменён пользователем; часть возвращена в очередь под дешёвый роутинг`
- `1 | P0-E6 | deepseek-v4-pro | bc0f1515-f820-480a-8661-973681584b27 | done | doc-lint 106/0; validator 53 | создан documents/plan/w0b-scaffold-plan.md (artifacts/contracts, apps/_shared, порядок P1-1…P1-10, non-goals, readiness)`
- `1 | P0-E1 | kimi-k3 | d338df00-a43e-4047-9d93-d620c76a254c | done | ID-set 77/77 equal; doc-lint 105/0; validator 53 | создан documents/plan/execution-record.md (per-task mapping, human-only checklist, §12 streams)`
- `1 | P0-B3 | claude-haiku-5-5 | ceb494a8-e8d2-4621-a171-3c69e86acf3c | done | python row check ok; doc-lint 104/0 | baseline rows 4–11, 13, 16, 22–27 = N/A (new artifact; first: <wave>)`

- **Пере-роутинг 2026-11-16 (директива пользователя):** дефолт → `opencode/go/deepseek-v4.1-flash`; сильные модели — только после двух подряд провалов гейта на одной части (ступени: `deepseek-v4-pro` → `qwen3.8-max`, последняя — только для P0-E5/P0-D7a/P0-D7b). Секция `## Model routing` переписана; апгрейды фиксируются здесь.
- **Приёмка wave 1 (оркестратор):** проверены `git status`/`git diff`, `node tools/doc-lint.mjs` (106/0), `pwsh ./tools/validate-architecture-rust.ps1` (53), содержимое обоих новых документов и diff `baseline-capture.md`. За зону никто не вышел; придуманных owner’ов/чисел не найдено.
- **Посторонние правки в дереве (не мои):** `products/Flora.Social/crates/modules/flora-content/migrations/0002_post_edits.sql`, `scripts/build-frc-i-mobile-ios.sh` — content-diff пустой (только line-ending шум git); не тронуты.
- **Замечание приёмки P0-E1:** в `execution-record.md` для P0-D4 independent reviewer указан `product owner` — планом эта роль для P0-D4 не названа; строка остаётся draft и уходит на подтверждение record-owner (architect).

### Wave 2 — 2026-11-16 (не стартовала)

- `2 | P0-E5, P0-D7a, P0-D7b, P0-E4 | — | — | canceled | — | все четыре запуска отменены пользователем до выполнения: запускаемые модель — платный `opencode/go/*`, не free-тир`
- **Директива 2026-11-16 (уточнение):** только free-тир — free DeepSeek V4.1 Flash (teamorouter); платные модели (`deepseek-v4-pro`, `qwen3.8-max`, `kimi-k3`, `gemini-4-argon`, `claude-haiku-*`) не использовать. Секция `## Model routing` переписана: во всех строках — free-тир.
- **Ограничение окружения:** `list_agents_and_models` возвращает slug’и только пространства `opencode/go/*`; free-ID teamorouter в этот список не попадает. Точная строка модели для `spawn_agent` запрошена у пользователя; до ответа subagent-волны не запускаются.
- Частичных файлов после отмены нет: `tools/architecture.toml` не создан, `documents/plan/ci-scope.md` отсутствует, зоны D7a/D7b не тронуты.
- Альтернатива без расхода subagent-бюджета: части P0-E5/P0-D7a/P0-D7b/P0-E4 выполняются в основном треде (модель треда — free DeepSeek V4.1 Flash).

### Wave 2 — 2026-11-16 (продолжение, основной тред)

- `2 | P0-E5 | free DeepSeek Flash (main thread) | — | done | tomllib: 53 crates / 28 decisions / 5 state_kinds / 9 forbidden / 4 edge_bans; crate set 53/53 equal to cargo metadata; dup names/paths/decisions/kinds = 0; bad paths/sources = 0; doc-lint 106/0; validator 53 | созданы tools/architecture.toml + tools/architecture.schema.md`
- **Модель:** `spawn_agent` отклонил `deepseek-flash-free` ("Model deepseek-flash-free is unavailable") — субагентный список содержит только `opencode/go/*`; часть выполнена в основном треде на free-модели, расход субагентов нулевой.
- **Осознанные границы P0-E5:** per-crate adjacency Flora.Client и крейты `libs/*`/`apps/_shared/*` не внесены — их создаёт P1; `[flora_client_adjacency]` оставлен резервом с `status = "planned"`;генератор и чтение валидатором — P1-7/P1-8 (отмечено в `[generator]`).
- `2 | P0-D7a | free DeepSeek Flash (main thread) | — | done (content) | doc-lint 107/0; validator 53; W2c1b-скан: остались только строки с явным split/aggregate (§0.10) | next-architecture.md (волна W2c1a/cutover), architecture.md (§1.1/§2.0 target note + §9), transition.md (W0b `apps/_shared` web-only + canary), committed-routes.md (`fgce/bindings/ts`), pre-execution-decisions.md (§4 + §10), w0a-decision-record.md (§8 errata item 14)`
- `2 | P0-D7b | free DeepSeek Flash (main thread) | — | done (content) | doc-lint 107/0; validator 53 | stage2b-rust-ui.md (§3.17 + 2 строки волн W2c1b-security/W2c1b-chat), documents/media/signed-urls.md §4.1 (Bearer→DPoP на `W9a` gate), documents/security/legacy-state-migration.md (суффиксы + errata §2.3: organizer cache → P6-2, chat-kinds discard)`
- `2 | P0-E4 | free DeepSeek Flash (main thread) | — | done (content) | doc-lint 107/0; validator 53 | создан documents/plan/ci-scope.md: 10 существующих CI jobs, 13 областей scope, 4 открытых решения (SLA → P0-D6)`
- **Sign-off (human-only):** P0-D7 требует diff + подпись web + FSCP + architect; P0-E4 — architect + CI owner; P0-E5 — architect (item 24). Агентская часть закрыта, подписи нет.
- **Гейты на конец волны 2:** `node tools/doc-lint.mjs` — 107 файлов, 0 битых ссылок; `pwsh ./tools/validate-architecture-rust.ps1` — 53 крейта, pass; `cargo fmt --all --check` — pass; `tools/architecture.toml` — tomllib + структурная сверка 53/53.

### Wave 3 — 2026-11-16 (подготовка human-гейтов)

- `3 | P0-D1/D2/D3, D5, D6, D8, D13 — draft; P0-D10/D11 — draft; P0-B6 — draft | free DeepSeek Flash (main thread) | — | done (drafts, unsigned) | doc-lint 110/0; validator 53 | созданы documents/plan/p0-decision-drafts.md, documents/security/form-token-contract-draft.md, documents/security/key-backup-rpo-draft.md`
- **Смысл волны:** plan §14 действия 5/6/8 требуют *подготовить* записи решений и таблицы sign-off. Подготовлено evidence + пустые поля решений; ни одно решение не принято, ни одна нормативная запись не изменена.
- **Что осталось на человека:** accept/waive ADR-04/09/11–15 и ADR-10 (только accept); именные подписи W0a §4; ratify items 35–39 + SLA; fallback window/date (P0-D13); три нормативных sign-off (P0-D5); cadence/RPO + restore drill (P0-B6); форма trust model и form-token статус после окна (P0-D10/D11); baseline rows 1–29 (P0-B2) + подпись (P0-B5); P0-E3 spike (нужен macOS/Xcode).
- **Блокер P1 неизменен:** без закрытия P0 decision-side exit волна P1 не стартует.

### Wave 4 — 2026-11-16 (harness и протокол замеров P0-B1/P0-B2)

- `4 | P0-B1/P0-B2 (подготовка) | free DeepSeek Flash (main thread) | — | done | self-test PASS (html 705 B / brotli 53 B; assets 734 B, 2 same-origin; latency p50 15.18 ms; sha256 манифеста сверен с файлами); doc-lint 111/0; validator 53 | созданы tools/baseline/{run-baseline.mjs, profiles.json, README.md}, documents/perf/baseline-protocol.md, .github/workflows/baseline.yml; ссылка из baseline-capture.md §3`
- **Что делает harness:** измеряет row 12 (HTML bytes raw/brotli), row 18 (same-/third-party script+css bytes), rows 14/20 (TTFB/total p50/p95/p99), rows 20/21 (SSE first-byte/reconnect), сливает внешние vitals (`--vitals`); пишет `baseline-report.{json,md}` + `manifest.json` с sha256 в `artifacts/baseline/` (каталог git-ignored). Запуск: `node tools/baseline/run-baseline.mjs --profile <id> --url <url>`.
- **Границы:** новые зависимости не добавлены — Lighthouse/Playwright для rows 1–3 остаются открытым решением perf/CI (`baseline-protocol.md` §4); 1k SSE concurrency и device-lab строки — не автоматизированы; пороги в harness не дублируются (единственный источник — `budgets.md`).
- **CI:** `baseline` — только `workflow_dispatch`, не входит в required status checks и не гейтит merge; `ci.yml` не тронут.
- **Состояние дерева:** пользователь закоммитил волны 1–2 + P0-E5 в `e4b9c6d` («2»); волны 3–4 и правки журнала остаются незакоммиченными (коммит не создавался агентом).

### Wave 4b — 2026-11-16 (vitals-обвязка и конфиг web-ci-раннера)

- `4b | P0-B2 vitals | free DeepSeek Flash (main thread) | — | done (transform + слияние проверены; браузерный прогон — нет) | collect-vitals self-test PASS; pipeline smoke: сервер → harness --vitals → exit 3 (sse skipped), manifest sha256 b0674386…; doc-lint 111/0; validator 53; YAML распарсен (7 inputs) | tools/baseline/vitals/{collect-vitals.mjs, lighthouse-flags.mjs, package.json, README.md}; baseline-protocol.md §4; workflow baseline.yml — шаг конвертации`
- **Что даёт:** `--print-flags` выдаёт готовую `npx lighthouse` команду под профиль (web-ci desktop/CPU×1, web-mobile, web-mobile-low-end CPU×4, throttling 4G по `budgets.md`); `--from-lighthouse` конвертирует отчёт в контракт vitals (ttfb/lcp/tbt/cls/inp), отсутствующие аудиты → `null` + warning, без оценок.
- **Проверено:** self-test конвертера на двух фикстурах (полная/разреженная, 5+3 утверждения) + пустой отчёт обязан падать; сквозной smoke: локальный сервер → замеры строк 12/18/14 → слияние vitals в строки 1–3 → `baseline-report.{json,md}` + `manifest.json`.
- **Не проверено и почему:** реальный браузерный прогон — в окружении нет Chromium/Lighthouse-обвязки, а закреплять версии вымышленными диапазонами запрещено. Поэтому путь через `npx` (без изменения lockfile); `inp_ms` остаётся `null` без interaction-trace.
- **Границы:** `tools/baseline/vitals` вне npm workspaces — корневой `package.json`/lockfile не тронуты; `web-webkit` и серверные профили адаптер отклоняет явной ошибкой; `--dry-run` помечен `"synthetic": true` и в `baseline-capture.md` не переносится.

### Wave 4c — 2026-11-16 (INP-трейс + слияние источников)

- `4c | P0-B2 INP | free DeepSeek Flash (main thread) | — | done (логика проверена; браузерный прогон — нет) | collect-inp self-test PASS (INP 200 / TBT 131 / медианы); run-baseline self-test стабилен ×3; слияние двух vitals в одном прогоне: inp 145 из трейса + lcp 1900/ttfb 210/cls 0.02 из Lighthouse, оба источника в отчёте; doc-lint 111/0; validator 53; YAML: 8 inputs / 9 шагов | tools/baseline/vitals/collect-inp.mjs; `--vitals` в run-baseline стал повторяемым со слиянием; workflow-шаги `Install Playwright`/`Collect INP trace` (opt-in input `inp`); README/протокол обновлены`
- **Причина правки self-test:** первая версия проверяла задержку на маршруте без задержки (порог 15 ms держался на loopback-шуме) — было флейки. Теперь отдельный `/slow` с 50 ms и порог 40 ms; три прогона подряд зелёные.
- **Не проверено:** реальный браузерный INP-прогон (нет Playwright/Chromium в окружении); `--self-test`/`--dry-run` покрывают агрегацию и форму контракта, но не драйвер браузера. INP здесь — lab-прокси (p98 худших длительностей по interaction), не field-данные.

### Wave 4d — 2026-11-16 (проверка на реальном браузере)

- `4d | P0-B2 INP e2e | free DeepSeek Flash (main thread) | — | done | playwright + Chromium установлены локально; collect-inp: runs 2/2 → `inp_ms=120`, `tbt_ms=70..71`, `ttfb≈153` (CDP 150 ms), `lcp≈194`; run-baseline с этим файлом → отчёт + `manifest.json` sha256 `318e987a…`, exit 3 (SSE skipped); все self-test PASS; doc-lint 111/0; validator 53 | правка: `collect-inp`/`collect-vitals` теперь создают родительский каталог для `--out``
- **Что подтвердилось на живом браузере:** драйвер запускается, CDP-троттлинг применяется (`ttfb≈153` = 150 ms эмуляции), `PerformanceObserver` собирает события (11 events), INP совпал с блокирующим обработчиком 120 ms, TBT = 120−50 = 70 ms, медиана по runs корректна, LCP считается, слияние в harness работает (`sources: playwright-trace`).
- **Найденный и исправленный баг:** `--out` в несуществующий каталог падал с `ENOENT` (run-baseline делал `mkdir`, конвертеры — нет). Теперь оба конвертера создают `path.dirname(target)`.
- **Окружение теста:** Playwright установлен в `tools/baseline/vitals/node_modules` (`--no-save --no-package-lock`, git-ignored), Chromium — в `%LOCALAPPDATA%\ms-playwright` (вне репо). Root `package.json`/lockfile не тронуты. Артефакты — `artifacts/baseline/**` (git-ignored).
- **Осталось непроверенным:** прогон `baseline`-workflow на GitHub runner с `inp=true` и реальный staging-URL — только они дают reference-профиль `web-ci`.

### Wave 5 — 2026-11-16 (готовность до старта P1)

- `5 | P0 pre-implementation | free DeepSeek Flash (main thread) | — | done | fmt pass; clippy workspace pass; tests 153/1297 passed/0 failed/7 ignored; deny advisories+bans+licenses+sources ok; npm run ci pass; Web 130 / Gov 68 pass; validator 53; doc-lint 111/0 | создан documents/plan/p0-exit-checklist.md: технический baseline + 11 шагов человека + что делать после`
- **Транзиент clippy:** первый `cargo clippy --workspace` упал на `flora-verification` (неразрешённые `infrastructure::repo`, `application::smtp::*`), повтор одиночного крейта и всего workspace — pass. Причина — устаревший инкрементальный target после `9d8f048` (lowercase dirs); в досье записан порядок действий, если повторится.
- **Порядок до P1 зафиксирован:** подписи W0a §4 → item 30 (ADR-10 accept; ADR-09/11–15) → ADR-04 → P0-D13 → P0-D6 → P0-D5 → P0-B6 → baseline rows 1–29 → P0-E3 → P0-D7 sign-off → P0-D8; затем первый коммит `P1-9`.

### P1 entry — 2026-11-16 (waiver + routing)

- **Entry-gate waiver (директива пользователя 2026-11-16):** `P0 decision-side exit` формально открыт (W0a §4 named signatures; item 30 ADR-09/10/11–15; baseline rows 1–29; item 34; item 39 — pending). Пользователь явно распорядился начать P1; P1 создаёт только scaffolds, production behavior не меняется. Waiver записан как divergence; гейт P0 не объявляется закрытым.
- **Маршрутизация P1:** секция `### P1 routing` добавлена; primary `teamorouter/deepseek-flash-free` (вызов проверен 2026-11-16), fallbacks: `opencode/go/deepseek-v4.1-flash` → `teamorouter/deepseek-flash`.
- **Baseline P1:** commit `52bad91`; дерево чистое до старта; 53 пакета; doc-lint 112/0; validator 53; fmt pass; `apps/_shared`, `artifacts/contracts`, P1-крейты отсутствуют.

### Wave P1-1 — 2026-11-16

- `P1-W1 | P1-9 | teamorouter/deepseek-flash-free | 93af3f5b-993b-48c9-a71b-09375e4e0880 | done | cargo metadata 53; doc-lint 112/0; validator 53; fmt pass | созданы apps/_shared/{README.md,server/README.md,ui/README.md}; crate-кода/workspace members/wasm-entry нет; git mv не выполнялся`
- `P1-W2 | P1-1 | teamorouter/deepseek-flash-free | d309f684-0130-4711-9a38-68911fb452cb | done | fmt pass; clippy pass; 12 tests pass; contract-schema pass (2 schemas, green/red fixtures); schema-diff 3/3; validator 54; doc-lint 112/0; packages 54 | backend/crates/flora-contracts-schema + artifacts/contracts/{README,shell,bff,bridge} + bridge_abi_version schema/fixtures + FscpContractsManifest + checked-in typify codegen; валидатор: категория backend-tooling`
- **Побочный эффект P1-1:** `Cargo.lock` переразрешён — `socket2 0.5.10 → 0.6.4` (hyper-util/quinn) и `getrandom 0.3.4 → 0.4.3` (tempfile) в пределах требований; к гейтам отношения не имеет, зафиксировано как divergence.
- `P1-W3 | P1-2 | teamorouter/deepseek-flash-free | 076a448e-a120-4888-8876-423c4af38a4f | done | fmt pass; clippy pass; 8 tests pass; validator 57; doc-lint 112/0; packages 57 | созданы products/flora-client/crates/{flora-client-api-contracts,flora-client-request,flora-client-state}; StateKind/ClientRequestMethod/owner mapping; валидатор принимает lowercase путь Flora.Client`
- `P1-W3b | P1-2 fix | opencode/go/deepseek-v4.1-flash | 78dd85e8-b921-41ed-b7b1-cc308df18705 | done | fmt pass; clippy pass; tests 7 pass; validator 57 | добавлен #[non_exhaustive] к StateKind и ClientRequestMethod (next-architecture §5)`
- **Подстановка модели (2026-11-16):** free-квота `teamorouter/deepseek-flash-free` исчерпана (402, сброс завтра). Все следующие волны — fallback 1 `opencode/go/deepseek-v4.1-flash` по директиве пользователя (Opencode приоритетнее teamorouter).
- `P1-W4 | P1-3 | opencode/go/deepseek-v4.1-flash | 32cd0cb0-fbfc-4743-b015-555b3d91afb4 | done | fmt pass; clippy pass; tests 40 pass (fscp-core 38, crypto 1, client 1); purity self-test 29/29; purity 3 crates/9 files/0 violations; node:test 39/39; validator 58; doc-lint 112/0; packages 58 | создан fscp-client skeleton; tools/check-fscp-purity.mjs + тесты; fscp-core/fscp-crypto не тронуты (test-only I/O маскируется)

### Wave P1-5 — 2026-11-16

- `P1-W5a | P1-4 | opencode/go/deepseek-v4.1-flash | 9c03bc98-8405-4a94-b644-714a77eb7926 | done | fmt pass; clippy pass; tests 18 pass; purity 0 violations; validator 59; packages 59 | flora-client-fscp-state + FscpState contract (opaque versioned payload) + fscp.* kind mapping; green/red fixtures`
- `P1-W5a2 | P1-4 fix | opencode/go/deepseek-v4.1-flash | 9c03bc98-8405-4a94-b644-714a77eb7926 | done | fmt pass; clippy pass; tests 18 pass; validator 59 | fail-closed на state_version > 1: UnsupportedStateVersion + v2 red fixture`
- `P1-W5b | P1-6a | opencode/go/deepseek-v4.1-flash | dcc9b26a-037f-45e0-9cab-b2614b9bd259 | done | fmt pass; clippy pass; tests 22 pass; contract-schema 4 schemas; schema-diff 6/6; validator 59; packages 59 | artifacts/contracts/shell+bff схемы, 7 $defs, green/red fixtures, snapshot v2 reject; generated Rust в apps/_shared/server/schema; probe plan`
- `P1-W5c | P1-6b | opencode/go/deepseek-v4.1-flash | c1aab59e-3042-4e9c-be6a-ecc84c08e810 | done | fmt pass; clippy pass; listener_partition 4/4; validator 59; doc-lint 112/0 | flora-api listener/route partition spec-as-test (4 families, disjointness, current 404 scaffold)`
- **Приёмка W5:** совместный прогон fmt/clippy/test/check/generate --check/purity/validator/doc-lint зелёный; validator 59, packages 59. P1-6a использует `regress` (уже в lock) для pattern-newtype; P1-4 отклоняет неизвестную новую версию state.

### Wave P1-6 — 2026-11-16

- `P1-W6 | P1-5 | opencode/go/deepseek-v4.1-flash | 6ed2c909-11fb-4902-a958-61159fe556b4 | done | fmt pass; clippy --all-features pass; tests 5/5 (all-features) + 0/0 (no-default); 3 profile builds; feature self-test 8/8; node:test 22/22; validator 60; doc-lint 112/0; packages 60 | flora-client-web profiles `core`/`fscp`; no chat/wasm-entry; tools/check-client-web-features.mjs`

### Wave P1-7 — 2026-11-16

- `P1-W7a | P1-7a | opencode/go/deepseek-v4.1-flash | eb6062b5-fdf6-4275-a336-eff0cb327320 | done | architecture-docs 60+2/28 in sync; self-test 48; doc-lint 112/0; validator 60; packages 60 | tools/architecture.toml: Flora.Client + social-web/gov-web products, 7 existing + 2 planned crates, backend-tooling, active adjacency; tools/architecture_docs.py; generated blocks в next-architecture §10.1.1 и status-matrix с маркерами BEGIN/END GENERATED`
- `P1-W7b | P1-7b | opencode/go/deepseek-v4.1-flash | 20dcf9e0-8ca9-44ee-af98-b0e725c2d77d | done | doc-lint 112/0 + 0 numeric TTL + 0 cross-doc; self-test 2 green/13 red; node:test 38/38; architecture-docs sync; validator 60 | tools/doc-lint.mjs: numeric TTL (Upstream/Render/form_token/bridge_ticket/service JWT/clock skew/idempotency) + W2c1b suffix + apps/_shared path rules; fixtures + node:test`

### Wave P1-8 — 2026-11-16

- `P1-W8a | P1-8a | opencode/go/deepseek-v4.1-flash | 2f4145de-b6fe-462e-acb1-6d1cfabf8dbb | done (после boundary fix) | validator 60; self-test 11/11; architecture-docs 60+2/28; doc-lint 112/0; FEP 21 + FPP 7 tests | валидатор читает tools/architecture.toml (python tomllib), registry equality 60/60, allowed_edges/edge_ban/adjacency/forbidden_crates, prefix-категория apps/_shared; parity edges уточнены`
- `P1-W8a-fix | FEP boundary | opencode/go/deepseek-v4.1-flash | 295fa3de-2e3d-4aff-a847-08b08c7873ca | done | fmt/clippy/tests pass; validator 60; doc-lint 112/0; architecture-docs sync | PersonhoodAttestor/PersonhoodLevel → fpp-contracts; flora-economy зависит от fpp-contracts, Social-контракт больше не владеет портом`
- `P1-W8a-docs | doc sync | opencode/go/deepseek-v4.1-flash | d433b5b5-3256-4604-b0b8-d9755b8639cd | done | doc-lint numeric/cross-doc 0; architecture-docs sync; validator 60 + self-test 11 | FEP/FGP/FPP ссылки на порт → fpp-contracts; architecture.schema.md статус потребителей обновлён`
- `P1-W8b | P1-8b | opencode/go/deepseek-v4.1-flash | 244ba3d5-f347-468c-bcd6-2a2769f9fb80 | done (verified existing gate) | ts-allowlist 431/2/1/23 accepted; 5 jobs green; self-test 10 red; node:test 48/48; validator 60; doc-lint 112/0; architecture-docs sync | обнаружен существующий tools/ts-allowlist.mjs + 4 baseline (committed): покрывает §7.5 (ts/js/native-bridge/import-boundary/LOC), оставлен единственным; новый параллельный `tools/allowlist.*` удалён`

### Wave P1-10 — 2026-11-16

- `P1-W10 | P1-10a | opencode/go/deepseek-v4.1-flash | 8b373a3c-a0d9-4a77-a359-179a0d7e5f1a | done (partial: budget/audit blocked) | YAML parse ok; 11 new jobs green locally; validator 60; doc-lint 112/0; architecture-docs 60+2/28; contracts 4 schemas/6 artifacts; allowlists 5 jobs; purity 0 violations | ci.yml: architecture-docs, doc-lint, ts/js/native-bridge/import-boundary, contract-schema/parity, shell-contract, feature-matrix, fscp-purity; security-audit.yml (non-blocking, red Next.js CVE); branch protection contexts 16`

### P1 final gate — 2026-11-16

- **Pass:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo deny check` (advisories/bans/licenses/sources ok); `npm run ci`; Web typecheck/test; Gov typecheck/lint/test (68); `node tools/doc-lint.mjs` (112/0, 0 numeric, 0 cross-doc); `doc-lint --self-test` + 38 node:test; `architecture-docs --check` + 48 self-test; validator 60 + 11 self-test; `ts-allowlist --check` + 10 red fixtures + 48 node:test; `check-fscp-purity` + 29 self-test; `flora-contracts-schema check` (4 schemas, green/red fixtures) + `generate --check` (6/6); feature-matrix 3 profiles; `npm --prefix apps/Web test`; `npm --prefix apps/Gov test`.
- **Open blockers (not fixed silently):** `security-audit` красный — Web 5 vulns (1 critical Next.js RCE), Gov 1 critical; fix = Next.js patch, owner web + security (P0-D6 SLA). `budget` job не подключён — absolute + baseline × 1.10 требуют P0-B2 baseline rows 1–29. `apps/Web` lint остаётся закомментированным (pre-existing eslint debt).
- **Tree:** 60 crates; generated blocks в `next-architecture.md` §10.1.1 и `status-matrix.md`; entry-gate waiver P0 записан; коммитов нет.

### Wave P2-1 — 2026-11-17

- `P2-1 | P2-S1a | opencode/go/deepseek-v4.1-flash | 25a8f8a7-8058-479e-83aa-dbba94404132 | done | fmt/clippy/test green; contract-schema 5 schemas; validator 61; architecture-docs 61+2/28; doc-lint 112/0; generate --check 6/6 | auth wire DTO (8 типов) → `flora-auth-contracts` с реэкспортом из `flora-auth`; `FscpEpochCheckRequest/Response` (camelCase) → `flora-messaging-contracts`; new `media-signing-contracts` + schema/green/red fixtures + `tools/architecture.toml`/root member; `next-architecture.md` §10.1.1 regenerated`
- `P2-1 | P2-F1a1 | opencode/go/deepseek-v4.1-flash | 41af31d7-257e-4d8e-9d12-caf4bfde68b8 | done | fmt/clippy/test green (28 unit + 2 doctests); purity 3 crates/18 files/0; validator 61; doc-lint 112/0 | `fscp-crypto`: `SecureRandom` port, X25519 (keypair/scalarmult/base, low-order reject), Ed25519 (seed‖pub, strict verify), XChaCha20-Poly1305 IETF, Argon2id13 (p=1), strict base64url, AAD v1/v1_1 byte-identical to TS vectors`
- **Приёмка волны:** зоны совпали (contracts vs `fscp-crypto`); test-diffs additive — только новые тесты; production-код без `unwrap()`/`expect()` (все совпадения — в `#[cfg(test)]`); `fscp-core` не тронут. `Cargo.lock` изменён обеими частями (generated, `--locked` гейты зелёные).
- **Зафиксированные решения приёмки:** `FscpEpochCheck` schema producer — `artifacts/contracts/messaging` (owner `flora-messaging-contracts`); media batch fail-closed на весь батч при чужом/неизвестном `media_id` (per-item error envelope в замороженной форме нет); `MediaSignResponse.exp` остаётся `i64` без bound в схеме (политика media origin/module); `SecureRandom` остаётся в `fscp-crypto` до появления второго потребителя; строгий Ed25519 `verify_strict` нормативен для нового Rust-слоя, выравнивание `fscp-core::verify_envelope_signature` — P2-F2 parity review.
- **Открытый вопрос к архитектору:** машинно-проверяемый per-crate Social adjacency для `media-signing-contracts` (сейчас — категория `module-contracts` + note; расширение схемы валидатора — P1-7/P1-8 owner).

### Wave P2-2 — 2026-11-17

- `P2-2 | P2-S1b | opencode/go/deepseek-v4.1-flash | cfeaa8d1-7597-4961-871d-9d977de3b425 | done | fmt/clippy/test green; fscp-core 44, flora-messaging 65, flora-api 32+5 listener; validator 61; doc-lint 112/0; contract-schema 7 | fscp-core::epoch_check (pure watermark decision); flora-messaging: migration `user_fscp_epoch_watermarks`, repo с SQL-guard, application service, оба маршрута `/_internal/fscp/epoch-check` + `/fscp/epoch-check`; flora-api path-aware rate-limit 60/min; listener partition spec обновлён`
- `P2-2 | P2-S1c | opencode/go/deepseek-v4.1-flash | 53b214f5-90d7-4bba-820d-b3e3d44d766d | done | contract-schema 7; schema-diff 12; TS codegen 4 файла; typecheck pass; ts-allowlist ok; validator 61; doc-lint 112/0 | auth/epoch-check schemas + green/red fixtures; TS renderer (fail-closed, без any); generated Rust copy epoch-check в `flora-client-api-contracts`; generated TS в `packages/flora-client-core/src/contracts/generated/``
- `P2-2-fix | P2-S1b | opencode/go/deepseek-v4.1-flash | cfeaa8d1-7597-4961-871d-9d977de3b425 | done | messaging 68 pass; clippy/fmt/validator/doc-lint green | account-block write-gate: epoch-check исключён (session restore для заблокированных), остальные POST — 403; 3 теста на точное совпадение путей`
- **Приёмка:** zones совпали; production-код без unwrap/expect; тесты additive; `Cargo.lock` — generated. Замечание: рабочий индекс застейджен целиком (`git status` — `M `/`A `) — не коммитил, не разстейдживал.
- **Open security decision:** watermark принимает максимум, заявленный любым аутентифицированным устройством — одно устройство может увести его вперёд и вызвать re-unlock остальных (DoS). До P3-7`/P3-G store — scaffold; production write выключен. Owner — security + messaging.
- **Open docs:** строка политики rate-limit `/fscp/epoch-check` в `architecture.md` §4.5 (owner docs/security) — отдельным docs-коммитом.
- **Не решено и не блокирует P2:** `format: uint64` в схеме как штатный приём для typify (зафиксировано локально в epoch-check/bridge); namespace-реэкспорт `generatedAuth` — временно до P2-S3.

### Wave P2-3 — 2026-11-17

- `P2-3 | P2-S2 | opencode/go/deepseek-v4.1-flash | 55fef390-88c5-463f-af78-d31ee9401223 | done | contract-schema 8; schema-diff 14; typecheck pass; Web 135/135; ts-allowlist ok; validator 61; doc-lint 112/0 | feed schema по `serialize.rs`, green/red fixtures; generated Rust+TS; `apps/Web/lib/socialApi.ts` — alias-ы `feedWire`, парсер заполняет required-поля; `socialApi.test.ts`; `contract-parity` += `cargo test -p flora-client-api-contracts``
- `P2-3 | P2-F1a2 | opencode/go/deepseek-v4.1-flash | 59e14e20-a989-4002-abe8-783a1c9a9f98 | done | fscp-crypto 48, fscp-core 48, doctests 2; purity 3/21/0; validator 61; doc-lint 112/0; `cargo check --workspace` pass | RKE (HKDF-SHA-256 + X25519 + XChaCha20-Poly1305 + recipient envelope); franking crypto (HMAC tag, receipt, disclosure seal/open, wrap v1/v2, bundle, verdict); checked-in vectors byte-identical`
- **Приёмка:** zones совпали, кроме осознанных: `apps/Web/lib/devLocalDemoData.ts` (required-поля demo-постов) и `tools/ts-allowlist*.json` (ratchet через `--update` для нового теста) — принято; `socialApi.ts` LOC ушёл вниз, baseline честный. Production-код без unwrap/expect; тесты additive.
- **Поведенческий шов:** wire `generatedAt`/`expiresAt` стали required `string`; offline-demo теперь возвращает `""` вместо `null`. UI использует `if (!generatedAt) return;` — falsy-семантика сохранена, `feed/page.tsx` не менялся.
- **Открыто:** UUID-поля feed — строки без `format: uuid` (решено в пользу простого генератора); `hasCommented` есть в wire, но не в нормализованном `contracts/feed.ts` (`mapCoreFeedPost` ставит `false`) — item P3-1; атрибуция падений `contract-parity` vs `web` — обсудить при росте consumer-тестов.
- **Divergence routing:** P2-F1b (Rust vector generators) отложен: его вектор-набор частично требует envelope/FSM build (P2-F2), поэтому генерация сейчас дала бы ложный DoD. Следующая F-часть — F2a (wire/envelope parity) после Stage 1 product.

### Wave P2-4 — 2026-11-17

- `P2-4 | P2-S3 | opencode/go/deepseek-v4-pro | ef02e34a-0396-45d8-a0fc-e4bb7e8b204c | done | typecheck pass; Web 153/153; lint 0/148; ts-allowlist 436/2; validator 61; doc-lint 112/0 | CSRF double-submit `__Host-flora_csrf` (Stage 1 baseline, stable across access refresh, rotate on login); `/login` → `generatedAuth`; BFF `POST /api/fscp/epoch-check` → `flora-api /_internal/fscp/epoch-check` (same-origin + Bearer + CSRF + rate-limit 60/min); adversarial suite (CSRF/fixation/replay/logout); CSP baseline asserts; refresh rotation/reuse/jti уже серверные — не тронуты`
- `P2-4-fix | P2-S3 | opencode/go/deepseek-v4-pro | ef02e34a-0396-45d8-a0fc-e4bb7e8b204c | done | Web 154/154; typecheck/lint/ts-allowlist/validator/doc-lint green | CSRF bootstrap для pre-existing сессий: первый успешный authenticated 2xx без cookie выдаёт токен; logout/2FA/epoch-check не требуют forced re-login`
- **Отложено осознанно:** `RenderContext`/form token single-use и nonce/strict-dynamic CSP — Stage 2B (W7a/G2); `flora-client` web token-free и shell-единственный-refresh-owner — Stage 2A (P3/W2b2); `flora-api` browser-facing Bearer-only + browser-path isolation — P4/W7a.

### P2 Stage 1 slice gate — 2026-11-17

- **Pass:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo deny check` (advisories/bans/licenses/sources ok); `npm run ci` (doc-lint + typecheck + lint + test); Web 154/154; contract-schema 8 schemas + schema-diff 14; `generate --check`; fscp-purity 3 crates/21 files/0; validator 61; doc-lint 112/0; architecture-docs 61+2/28; ts-allowlist 436 hand-written / 2 generated / 23 accepted boundary.
- **P2 exit не объявляется закрытым:** F-дорожка (F1b vector generators, F2a–d 25 TS-тестов, F3 review package) не выполнена; security sign-off P2-S1/S2/S3/F — human-only. Stage 1 product (S1+S2+S3) — зелёный.
- **Tree:** 61 крейт; изменения не коммичены (индекс застейджен пользователем/внешним процессом до волны 3, не агентом).

### Wave P2-5 — 2026-11-17

- `P2-5 | P2-F2a1 | opencode/go/deepseek-v4-pro | 9e396b5a-b87d-4f82-b05d-c3b90f4bf77c | done | fmt/clippy/test green; fscp-client 63; fscp-crypto 48; fscp-core 48; purity 3/27/0; validator 61; doc-lint 112/0 | `fscp-client`: canonical comparator, plaintext-модель/нормализация, preview-хелперы, wire-envelope build/decrypt/hardening/подпись/паддинг/категории, safety number v1; портированы `canonicalJson`, `envelope-roundtrip`, `envelopeHardening` (кроме anti-DoS-блока), `fscp`, `goldenVectors`, `transcriptVector`, `webParity``
- **Divergence cut:** `revokedDeviceVector` зависит от `conversationSession` → перенесён в F2b1; `d2dRecoveryVector` зависит от `deviceRecovery` → F2c; `hybridKemVector` — FCS-2 (ML-KEM), вне FCS-1 parity. F2a закрыт частью F2a1.
- **Отклонение:** `build_fscp_wire_envelope` принимает сырой `message_payload: Option<Value>` для forward-compat (как TS `JSON.stringify`), типизированный путь — через `normalize_fscp_message_plaintext`. Записано как открытый вопрос к F2b.

### Wave P2-6 — 2026-11-17

- `P2-6 | P2-F2b1 | opencode/go/deepseek-v4-pro | 9f9c9b26-1c1a-4147-808c-20910dfd0146 | done (run canceled by user after code landed; accepted at gate) | fmt/clippy/test green; fscp-client tests grew; fscp-crypto 48; fscp-core 48; purity 3/29/0 | `fscp-client/src/conversation_session.rs` (FSM, anti-DoS порог 3, device-revocation policy, re-handshake) + `revoked_device_vector.rs` (golden vector) + anti-DoS-кейсы; типизированная ошибка outbound вместо `throw``
- **Модель-директива 2026-11-17:** дальнейшие части — `teamorouter/deepseek-flash` (обычный DeepSeek V4.1 Flash от teamorouter). Предыдущая pro-часть была отменена пользователем; код уже был записан и принят по гейту, повтор не выполнялся. При отказе teamorouter — fallback `opencode/go/deepseek-v4.1-flash`, с записью подстановки.

### Wave P2-7 — 2026-11-17

- `P2-7 | P2-F2b2 | teamorouter/deepseek-flash | 2f2f727e-83fb-4208-8c44-c0ca9490725b | done | fmt/clippy/test green; fscp-client 96; fscp-crypto 48; fscp-core 48; purity 3/31/0; validator 61; doc-lint 112/0 | `fscp-client/src/notification_preview.rs` (build/bundle/parse/open, AAD, padding buckets, truncation, typed errors) + `notification_preview_tests.rs`; оба TS-кейса и unit-тесты портированы; decrypt делегирован в `fscp_crypto::open_notification_preview``
- **Divergence:** ambient clock/RNG не вводились: `preview_id`, `issued_at`, `now`, bundle ids — инжектируются (purity); `previewId` вынесен из vector-overrides; RFC 3339-only parsing строже TS `Date.parse`; двойной parse (client + crypto) принят как замороженный API.
- **Остаток F2:** F2b3 (group + organizer), F2c (keyBackup/bootstrap/sync/loginHandoff/deviceRecovery/d2d), F2d (franking-тесты). `hybridKemVector` — FCS-2, вне FCS-1 parity.

### Wave P2-8 — 2026-11-17

- `P2-8 | P2-F2b3a | teamorouter/deepseek-flash | f89f262a-9b91-448f-960f-b2b37e2879d9 | done | fmt/clippy/test green; fscp-client 112; fscp-crypto 48; fscp-core 48; purity 3/33/0; validator 61; doc-lint 112/0 | `fscp-client/src/group.rs` (fscpg1:, group AAD-домены, N получателей, build/decrypt/подпись, self-copy) + `group_tests.rs`; все 9 TS-кейсов + 7 негативных`
- **Проверка 25-тестового DoD:** `conversationSession.test.ts` (7 кейсов) полностью покрыт unit-тестами F2b1; отдельный порт-файл не нужен.
- **Divergence:** wire-порядок взят из TS `FscpGroupEnvelopeWire` (не из моего списка в брифе); поиск строки — по `userUuid` как в TS; `waveform` — `Vec<i64>` (существующая модель); RKE — через `wrap_message_key`/`unwrap_message_key`, не через DM-специфичные `build_recipient_key_envelope`.

### Wave P2-9 — 2026-11-17

- `P2-9 | P2-F2b3b | teamorouter/deepseek-flash | e43cd76e-a3ef-40bf-ac3c-c374f1e975a5 | done | fmt/clippy/test green; fscp-client 127; fscp-crypto 48; fscp-core 48; purity 3/35/0; validator 61; doc-lint 112/0 | `fscp-client/src/organizer.rs` (fscporg1:, state/key AAD, entity/state-модель + нормализация, build/decrypt, field-order golden) + `organizer_tests.rs`; все 5 TS-кейсов + 10 негативных`
- **Divergence:** время инжектируется (`client_updated_at`, `now_ms`) вместо ambient; raw `Value` на build с нормализацией; структурные проверки `keyEnvelope`/`preKeyId`/`aead.name` добавлены на decrypt (сервер их и так требует, fail-closed); `avatarUri` — три-состояние; флаги — `BTreeMap`.
- **Не проверено:** perf-бюджет organizer p95 ≤ TS baseline × 1.10 (load-fixture нет) — остаётся как отдельная perf-проверка P2-F2/F3.

### Wave P2-10 — 2026-11-17

- `P2-10 | P2-F2c1 | teamorouter/deepseek-flash | 85e7539c-49c4-40a5-ab09-5cde71d7b3ef | done | fmt/clippy/test green; fscp-client 148; fscp-crypto 48; fscp-core 48; purity 3/38/0; validator 61; doc-lint 112/0 | `fscp-client/src/key_backup.rs` (модели, parse, epoch-set hash/integrity, AAD, create/decrypt/classify, recovery) + `resilience.rs` (только `FscpBackupError` таксономия) + `key_backup_tests.rs`; все 7 TS-кейсов + 11 доп.`
- **Boundary:** `withFscpRetry`/`FscpDeadline`/`classifyTransportFailure`/sleep/HTTP-ошибки — транспортный слой (Stage 2A `flora-client`), в I/O-free ядро не перенесены; в ядре только `FscpBackupError::kind`.
- **Отклонение:** `primaryKeyEpochId` сверяется с plaintext, но не обязан входить в `keyEpochs` (как TS); типизированный `status` enum строже TS-строки в hash; `subtle` добавлен как workspace-зависимость для constant-time compare; `Missing`-state объявлен, но заполняется HTTP-вызывающим.
- **Мусор в корне:** `?? nul` (29 B, `bash: svn: command not found`) — артефакт шелла, не агентский код; не удалял, не коммитил.

### Wave P2-11 — 2026-11-17

- `P2-11 | P2-F2c2 | teamorouter/deepseek-flash | f7a482c3-57d8-40c8-91b8-e6636c0d8aa2 | done | fmt/clippy/test green; fscp-client 184; fscp-crypto 48; fscp-core 48; purity 3/41/0; validator 61; doc-lint 112/0 | `fscp-client/src/device_recovery.rs` (D2D конверт, AAD, build/open, 5 категорий ошибок, device-approve canonical) + `device_recovery_tests.rs` + `d2d_recovery_vector.rs`; 11 TS-кейсов + 5 golden + негативы`
- **Divergence:** `deny_unknown_fields` на конверте (строгость сервера; TS терпит лишние поля); malformed base64 ephemeral/salt/nonce/ciphertext → `decrypt_failed` (порядок TS); build принимает 32-байтный seed или 64-байтный libsodium secret; `device_agreement_public_key_id` — реэкспорт из `fscp-core`.
- **Прогресс F2 (по 25 TS-тестам):** закрыты 15 — canonicalJson, envelope-roundtrip, envelopeHardening (вкл. anti-DoS), fscp, goldenVectors, transcriptVector, webParity, revokedDeviceVector, notificationPreview, group, chatOrganizer, conversationSession (unit-тесты), keyBackup, deviceRecovery, d2dRecoveryVector. Осталось 9: bootstrap, loginHandoff, syncOnLogin + шесть franking*. `hybridKemVector` — FCS-2, вне parity.

### Wave P2-12 — 2026-11-17

- `P2-12 | P2-F2c3a | teamorouter/deepseek-flash | 54e4194e-3396-40f3-942d-e78d51dbd6d4 | done | fmt/clippy/test green; fscp-client 214; fscp-crypto 48; fscp-core 48; purity 3/46/0; validator 61; doc-lint 112/0 | `local_material.rs` (identity/derive/self-check/record-кодек) + `recovery_phrase.rs` + `recovery_wordlist_en_v1.rs` (2048 слов, сверено с TS); +30 тестов`
- **Boundary:** storage adapter, `load/persist/clear`, `loadOrCreateFscpLocalMaterial` — host/transport; в ядре только pure material/record-кодек. Wordlist — `static [&str; 2048]`, порядок сверен скриптом.
- **Отклонение:** `FscpProfileRecord` + чистый base64url-кодек включены как единственное место правила `"" → None`; `generate_recovery_phrase` → `Result` (RNG может отказать); fail-closed 64-байтный signing secret.
- **Мусор:** `nul` удалён агентом (собственный shell-артефакт); рабочее дерево чисто от него.

### Wave P2-13 — 2026-11-17

- `P2-13 | P2-F2c3b | teamorouter/deepseek-flash | ad783a5c-7f30-425e-b6f3-10896d2d211a | done | fmt/clippy/test green; fscp-client 264; fscp-crypto 48; fscp-core 48; purity 3/50/0; validator 61; doc-lint 112/0 | `bootstrap_policy.rs` (статусы/result + 6 pure helpers + `should_prefer_backup_over_local`) + `login_handoff.rs` (single-use TTL stash, injected now/ttl); портированы 4 `accountRequiresKeyRestore` кейса и все `loginHandoff.test.ts` кейсы (+50 тестов)`
- **Boundary (архитектурное уточнение):** `resolveFscpMaterialOnDevice`/`ensureKeyBackupOnServer`/`syncFscpOnLogin`/retry/deadline/owner-mutex — transport/storage, переносятся в `flora-client` (Stage 2A/P3), не в I/O-free kernel. Соответственно `bootstrap.test.ts` (8 resilience-кейсов) и `syncOnLogin.test.ts` — transport-тесты, а не kernel-parity.
- **Прогресс F2:** 16 из 24 in-scope тестов закрыты (вкл. `loginHandoff`); осталось 6 franking-тестов (F2d) + 2 transport-residual (`bootstrap` orchestration, `syncOnLogin`). `hybridKemVector` — FCS-2.
- **Отклонение:** убран best-effort setTimeout (wall-clock в `take` — авторитетная проверка TS); `should_prefer_backup_over_local` → `Result`; flexible base64 в policy (не в crypto); `base64` — workspace-зависимость `fscp-client`.

### Wave P2-14 — 2026-11-17

- `P2-14 | P2-F2d1 | teamorouter/deepseek-flash | 192ea2c0-f6dc-4a18-8088-858f4b2aaf43 | done | fmt/clippy/test green; fscp-client 309; fscp-crypto 48; fscp-core 48; purity 3/55/0; validator 61; doc-lint 112/0 | `franking.rs` — тонкий фасад над `fscp-crypto::franking`/`fscp-core::franking` + `franking_report_blocked_by_missing_receipt` + `parse_franked_plaintext_v1`; портированы `frankingVector`, `frankingWire`, `frankingWireVectorV1_1``
- `P2-15 | P2-F2d2 | teamorouter/deepseek-flash | d4af6db5-de92-4148-a3a7-8c5055c2baa5 | done | fmt/clippy/test green; fscp-client 345; fscp-crypto 48; fscp-core 48; purity 3/59/0; validator 61; doc-lint 112/0 | `franking_disclosure.rs` — review-фасад (TS-форменные типы) + `frankingBundle`, `frankingDisclosure`, `frankingDisclosureBundleVector` (golden v2)`
- `P2-16 | P2-F3 | orchestrator (main thread) | — | done (agent part) | doc-lint/validator/architecture-docs green | создан `documents/plan/p2-f2-parity-review.md`: матрица 25 тестов (22 kernel full, 2 transport-residual, 1 FCS-2), residual registry с owner/date, заморозка SHA-256 векторов, evidence, review checklist, open questions`
- **F2 kernel status:** 22/25 TS-тестов закрыты; `fscp-client` 345. Transport-residual: `bootstrap` orchestration (8 кейсов) и `syncOnLogin` → `flora-client` (P3). `hybridKemVector` — FCS-2. Perf-бюджеты не замерены (load fixture).
- **P2-F2 не объявлен закрытым:** нужны transport-тесты в P3, perf-замеры и security sign-off (human). Открытых P1/P2 в kernel нет.

### P2 exit gate — 2026-11-17

- **Baseline:** commit `0072269` (`arch`), дерево чистое (перед exit закоммичено пользователем: `p2`, `p2-f2c3b`, `p2-f2c2`, `p2 s1-3`).
- **Pass:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm run ci`; Web typecheck/test 154/lint 0 errors; Gov typecheck/test 68/lint 0 errors; validator 61; purity 3/59/0; doc-lint 113/0; architecture-docs 61+2/28; contract-schema 8; schema-diff 14; ts-allowlist 436/2; feature-matrix 3 profiles.
- **Fail/blocked:** `cargo deny check` — `RUSTSEC-2026-0543` chrono unmaintained, safe upgrade нет (advisory DB обновился после P1-baseline); FSCP parity-target 22/25 (transport-residual `bootstrap`/`syncOnLogin` → P3; `hybridKem` — FCS-2); perf-бюджеты `budgets.md` строки 53/64 не измерены; security sign-off P2-S1/S3/F — human-only; pre-existing `security-audit` red (Next.js CVEs).
- **Verdict:** P2 exit **не закрыт**; `W2c1a` не разрешён. Создан [`documents/plan/p2-exit-checklist.md`](p2-exit-checklist.md): baseline, покритериальный verdict, 5 блокеров с owner/action/evidence, порядок после закрытия.
- **Решение по chrono не принималось:** молчаливый `ignore` в `deny.toml` не добавлялся — это security/architect decision (ignore с owner/date vs ADR миграции на `jiff`/`time`).

### P2 exit remediation — 2026-11-17

- **Chrono (блокер 1, вариант B):** создан [`ADR-24`](../adr/ADR-24-chrono-to-time-migration.md) — `chrono → time` (`OffsetDateTime`, UTC; `sqlx` feature `time`; wire/БД не меняются; `jiff` не вводится). ADR-24 добавлен в `tools/architecture.toml` decisions и сгенерированный реестр `status-matrix.md`; индекс `documents/adr/README.md` обновлён. Миграция staged (6 шагов), **не выполнена** — `cargo deny` остаётся красным до её завершения.
- **FSCP transport (блокер 2):** [`p3-transport-plan.md`](p3-transport-plan.md) — порты `E2eApi`/`KeyStorage`/`Clock`/`RetrySleeper`/`Kdf`/`Telemetry`, маппинг 8 bootstrap + 12 syncOnLogin кейсов, DoD; residual закрывается в P3-1.
- **Perf (блокер 3):** [`fscp-perf-protocol.md`](fscp-perf-protocol.md) — сценарии crypto/ratchet/group 128/backup/restore/device recovery/organizer, профили `web-mobile-low-end`/`mobile-ref`/`server-ref`, протокол p50/p95/p99, TS baseline; числа не выдумывались.
- **Security sign-off (блокер 4):** [`p2-security-signoff.md`](p2-security-signoff.md) — evidence matrix S1/S3/F, 8 открытых вопросов с предлагаемой позицией, таблица подписей (pending).
- **Next.js (блокер 5):** `next@16.4.6` в Web (`^16.4.6`) и Gov (`16.4.6`); `npm audit --omit=dev` → 0/0; Web typecheck/test 154/lint 0 errors; Gov typecheck/test 68/lint 0 errors; `security-audit` job (`--omit=dev`) зелёный. Dev-only audit residual (Web 15) вне production/CI job. `next build` smoke не выполнялся (нет полного env) — ручной шаг.
- **P2 exit status:** всё ещё **не закрыт**. Осталось: завершить ADR-24 миграцию (или отдельное решение), закрыть transport-тесты в P3-1, замерить perf, получить security sign-off. Security-audit (production) снят с блокеров.

### ADR-24 migration — 2026-11-17

- **Step 1:** `time = 0.3.53` добавлен в `[workspace.dependencies]` (`std/formatting/parsing/serde/macros`); `sqlx` features += `time` рядом с `chrono`; `cargo check --workspace` — pass.
- **Wave 1 (FSCP):** `fscp-core`, `fscp-crypto`, `fscp-client`, `fscp-mobile-ffi` — `chrono → time` (`OffsetDateTime`, `Duration`); wire-формат закреплён `RFC3339_MILLIS_UTC` (`[subsecond digits:3]` + literal `Z`) и проверен вектором/тестами. Гейты: fscp-client 345, fscp-crypto 48, fscp-core 48; purity 3/59/0; clippy/fmt pass.
- **Интеграция:** единственный внешний разрыв — `flora-messaging::is_fresh_at(Utc::now())`; точечно заменён на `time::OffsetDateTime::now_utc()` + `time` в deps (остальной модуль — chrono до волны 4). `cargo check --workspace --all-targets` — pass; `flora-messaging` тесты pass.
- **Остаток:** 104 файла с chrono (Social-модули, FIRA, FEP, parity, shared, contracts); волны 2–4 по ADR-24. `cargo deny` остаётся красным до шага 6 (удаление chrono).
- **Структурное ограничение:** `DateTime<Utc>` присутствует в публичных контрактах (`users-contracts`, `messaging-contracts`, `notifications-contracts`, `verification-contracts`) и в `flora-shared::dotnet_time`; поэтому волны 2–4 нельзя держать зелёными по отдельности — остаток миграции должен идти одним согласованным срезом (контракты + все потребители) с единым integration gate.

### ADR-24 migration complete — 2026-11-17

- **Wave 2:** контракты (`users/messaging/notifications/verification`) + `flora-shared` → `time`; chrono-совместимый serde-адаптор вынесен в `flora_shared::time_fmt` (RFC3339 0/3/6/9 знаков с хвостовыми нулями + serde; wire сохранён).
- **Wave 3a:** `fira-core` + `flora-economy` → `time`; FIRA-векторы бит-в-бит (md5 9 файлов + реплей 7 проверок).
- **Wave 3b:** `flora-auth`/`flora-verification`/`flora-users`, `flora-content`/`flora-music`, `flora-messaging`/`flora-chat-organizer`, `flora-notifications` → `time`; строковые timestamp-ы через `flora_shared::time_fmt`; serde-адаптер где нужно.
- **Wave 3c:** `flora-social` + `backend/Tests/parity` → `time`; `cargo check --workspace --all-targets` — pass.
- **Step 6:** `chrono` удалён из `[workspace.dependencies]` и `sqlx`-feature; `cargo tree -i chrono` — пуст; `cargo deny check` — **advisories ok** (попутно `lettre 0.11.22 → 0.11.24`, RUSTSEC-2026-0560/0561).
- **Гейты:** fmt; clippy workspace; check workspace --all-targets; targeted `cargo test -p flora-users -p flora-parity` (после `cargo clean`: диск C: был 100%, `target` 110 GB); validator 61; purity 3/59/0; doc-lint 119/0; architecture-docs 29; `cargo deny` зелёный.
- **Не завершено:** полный `cargo test --workspace` после чистой сборки был приостановлен пользователем (до этого падал на заполненном диске); запустить отдельно для финального P2/P3 гейта.
- **P2 exit:** блокеры chrono и security-audit сняты; остаются FSCP transport (P3-1), perf-замеры, security sign-off.
- **P2 exit re-run (post-ADR-24, 2026-11-17):** `cargo test --workspace` — pass (полный прогон на чистой сборке); `npm run ci` — pass; `cargo deny check` — advisories/bans/licenses/sources ok; fmt/clippy/validator/purity/doc-lint/architecture-docs — зелёные. Технические гейты P2, кроме FSCP transport/perf, закрыты.

### P3 entry — 2026-11-19 (baseline)

- commit `3544e5f` (`arch`), дерево чистое до старта P3; 61 крейт; `flora-client` ещё не создан (есть `flora-client-{api-contracts,request,state,fscp-state,web}`).
- Baseline гейты: `cargo fmt --all --check` pass; `pwsh ./tools/validate-architecture-rust.ps1` — 61; `node tools/doc-lint.mjs` — 119/0/0/0; полный набор P2 exit re-run на этом же коммите — `fscp-client` 345, `fscp-crypto` 48, `fscp-core` 48, purity 3/59/0, architecture-docs 29.
- **Divergence (P2 exit):** формально открыт на human-пунктах — security sign-off P2-S1/S3/F и perf-замеры FSCP ([`fscp-perf-protocol.md`](fscp-perf-protocol.md) §5 — human/CI-only); transport-остаток (`bootstrap` orchestration, `syncOnLogin`) закрывается в P3-1 по [`p2-exit-checklist.md`](p2-exit-checklist.md) §4. План не переписывается — запись в журнале.
- **Маршрутизация P3:** секция `### P3 routing — 2026-11-19` добавлена; primary `teamorouter/deepseek-flash`, Tier A — `opencode/go/deepseek-v4-pro`, fallback `opencode/go/deepseek-v4.1-flash`, оркестратор — `opencode/go/deepseek-v4.1-flash`.

### Wave P3-1 — 2026-11-19

- `P3-1a | P3-1 (transport core) | teamorouter/deepseek-flash | 793faf02-2061-4b26-8a93-ab43296f1713 | done | fmt pass; clippy -p flora-client pass; test -p flora-client 43+11+1=55 pass; cargo check --workspace --all-targets pass (43 s); validator 62; arch-docs 62+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / fscp-core 48 без изменений | создан `products/flora-client/crates/flora-client` — I/O-free transport core: порты `Transport`/`TransportStream`/`Clock`/`Rng`/`Telemetry`/`Storage` (объявлен), `Backoff` (экспонента+cap+±25 % jitter из `Rng`), `SseParser`+парсеры сигналов, `SignalsStream::run_attempt` (FSM одной попытки, возвращает задержку драйверу — таймера в ядре нет); per-attempt request через `flora-client-request`; `Storage` не подключён (`StateStore`/`ClientStateEnvelope` — P3-4); регистрация в root `Cargo.toml` + `[[crate]]` в `tools/architecture.toml` + регенерация §10.1.1 (61→62)`. Гейты и приёмка — оркестратор: тесты сильные (точные значения, порядок телеметрии, resync-семантика), не подогнаны; `unwrap/expect/panic` — только в `#[cfg(test)]`; нет ambient clock/RNG, `cfg(target_arch)`, FSCP-зависимости, async-рантайма.
- **Divergence (cut):** `P3-1` разрезан на `P3-1a` (transport core) + `P3-1b` (web cutover `apiClient`/`authorizedFetch`/`realtimeApi`, `flora-client-web` профиль `core`, wasm, rollback) — строка роутинга не менялась (одна часть), разрез — в журнале.
- **Принято осознанно:** ребро `flora-client → flora-client-api-contracts` не объявлено (нет потребляющих DTO; добавится первым потребителем) — сужение разрешённого §8.1 набора, не расширение; `#[non_exhaustive]` снят с трёх закрытых словарей (зеркалят закрытые TS-юнионы); сброс backoff при успешном открытии — паритет с TS `reconnectAttempt = 0`.
- **Frozen invariants P3-1a (для следующих волн):** `flora-client` — deps только `flora-client-request`/`flora-client-state` (+`flora-client-api-contracts` при первом потребителе); FSCP-зависимость запрещена §8.1; I/O-free; async только через `-> impl Future` в трейтах (RPITIT), без `async-trait`/`futures`/`tokio` в библиотеке; adjacency-entry не расширяется.
- **Открытое архитектурное решение (блокирует P2 blocker 2, не P3-1):** куда переезжает FSCP-оркестрация (`bootstrap`/`syncOnLogin`/`E2eApi`/`KeyStorage`) — вопрос 4 [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §6; `p3-transport-plan.md` кладёт их в `flora-client`, что запрещено §8.1. Нужно решение пользователя/архитектора (отдельный `flora-client-fscp` / `flora-client-chat` / иное).
- **Мелкий долг (docs-only):** комментарий в `tools/architecture.toml` (~L645) ещё перечисляет `flora-client` среди будущих крейтов; `p3-transport-plan.md` §2/§5 требует синхронизации под §8.1.
- **Tree:** 62 крейта; коммитов нет.
- **Решение пользователя 2026-11-19 — новый крейт `flora-client-fscp`:** FSCP-оркестрация (`bootstrap`/`syncOnLogin`/`E2eApi`/`KeyStorage`/`Kdf`) выносится в отдельный крейт, а не в `flora-client` (запрещено §8.1) и не в `flora-client-chat` (ломает W9a: `flora-client-ffi` без `chat` должен бутстрапить FSCP). Нормативный §8.1 [`next-architecture.md`](../../next-architecture.md) обновлён: строка крейта в таблице + FSCP-разрешённый список + активация (`P3-1`) + §8 map `.../fscp`. Зависимости крейта (adjacency): `fscp-client`, `flora-client`, `flora-client-state`, `flora-client-fscp-state`; `flora-client-api-contracts` не тянется (e2e/key-backup DTO там нет — wire через `serde_json::Value`, как в `fscp-client::key_backup`). Это закрывает открытый вопрос 4 [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §6.

### Wave P3-2 — 2026-11-19

- `P3-2a | flora-client-fscp crate + ports + resilience | teamorouter/deepseek-flash | ce2471dd-7506-496d-a97f-6398da3b0523 | done | fmt pass; clippy -p flora-client-fscp pass; test -p flora-client-fscp 9 pass; cargo check --workspace --all-targets pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / flora-client 55 без изменений | создан `products/flora-client/crates/flora-client-fscp`: порты `E2eApi` (5 вызовов, payloads `Value`), `KeyStorage` (`FscpProfileRecord`), `Argon2idParams`+`Kdf`, `Sleeper` (+ реюз `Clock`/`Rng`/`Telemetry` из `flora-client`); `resilience.rs` — `with_fscp_retry`/`FscpDeadline`/`classify_transport_failure`/`FscpOperationError` (закрытое объединение `Transport|Backup|DeadlineExceeded`); deps ровно §8.1-набор; регистрация в root `Cargo.toml` + `[[crate]]` + adjacency + регенерация §10.1.1`. §8.1 [`next-architecture.md`](../../next-architecture.md) обновлён (таблица + FSCP-список + активация `P3-1` + §8 map).
- **Приёмка (оркестратор):** parity `classify`/retry-цикла сверена с `products/FSCP/ts/src/resilience.ts` строка-в-строку (deadline/network → transient; 404 → not_found; 408/425/429/5xx → transient; AEAD tag → wrong_password; KDF/protocol/unknown → permanent; `throw lastError ?? DeadlineExceededError`); тесты сильные (счётчики портов, матрица из 15 классификаций, вектор sleep, счётчик RNG), не подогнаны; нет `unwrap`/ambient clock/RNG/`cfg(target_arch)`/async-рантайма; deps ровно frozen-набор.
- **Отклонения (осознанные):** введён `FscpOperationError` (типизированный вход `classify`/retry; в TS — `unknown`); `Kdf`-провал типизирован `FscpBackupError{kind: kdf_failed}` (переиспользование таксономии); `FscpDeadline` держит `&dyn Clock`; telemetry `login_sync_outcome` остаётся в вызывающем (как в TS).
- **Frozen invariants P3-2a:** `flora-client-fscp` deps = `fscp-client` + `flora-client` + `flora-client-state` + `flora-client-fscp-state`; I/O-free; `with_fscp_retry` оборачивает только идемпотентные чтения (никогда `put_key_backup`).
- **Остаётся (следующие волны):** P3-2b `keys` (load/persist/clear/loadOrCreate) + `keyBackup` bootstrap-хелперы; P3-2c `syncOnLogin` (`ensureKeyBackupOnServer`/`syncFscpOnLogin`, 12 кейсов); P3-2d `resolveFscpMaterialOnDevice` (8 кейсов) — вместе они закрывают P2-блокер 2. Адъяценси `flora-client-web`/`flora-client-ffi` ещё не содержат `flora-client-fscp` — добавит первый потребляющий профиль (P3-1b/P3-3/W9a).
- **Tree:** 63 крейта; коммитов не было.
- **Решение (P3-2b, 2026-11-19):** в deps `flora-client-fscp` добавлен `fscp-crypto` — единственный владелец строгого base64url (`fscp_crypto::base64url::{encode,decode}`) и `BOOTSTRAP_KEY_EPOCH_ID` (реэкспорт `fscp-contracts`); дублировать это в клиенте запрещено. Прецедент — `flora-client-web` уже зависит от `fscp-crypto`. §8.1 и `[flora_client_adjacency]` обновлены.
- **Границы P3-2b:** `load_or_create` (в TS `@deprecated`) НЕ портируется здесь — его современная замена `resolveFscpMaterialOnDevice` идёт в P3-2d вместе с решением RNG/identity-шва (нужен `SecureRandom`).
- `P3-2b | keys + keyBackup bootstrap helpers | teamorouter/deepseek-flash | d4c0cd99-4267-449c-a356-11d37c164d7e | done | fmt pass; clippy pass; test -p flora-client-fscp 9+8+7=24 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | `src/keys.rs` — `clear`/`load`/`persist` local material через `KeyStorage` + реэкспорт ядровых `derive_agreement_public_key_bytes`/`agreement_public_key_base64_url`/`local_material_self_check`; `src/key_backup_bootstrap.rs` — `bootstrap_plaintext_from_local_material`/`restore_local_material_from_backup_plaintext`; закрытые `FscpKeyMaterialError<E>`/`FscpKeyBackupBootstrapError`; `fscp-crypto` — единственная новая зависимость`. 15 новых тестов.
- **Приёмка P3-2b (оркестратор):** parity сверена с TS `keys.ts`/`keyBackup.ts`: асимметрия пустого owner (clear — no-op, load — `None`, persist — ошибка) и то, что хранилище при этом не трогается; epoch id из `fscp_crypto::BOOTSTRAP_KEY_EPOCH_ID`; public half = `signing[32..]` (`ED25519_SEED_BYTES == 32` — сверено) = TS `subarray(32,64)`; camelCase wire-имена без snake_case-утечки; выбор эпоха по primary id — decoy-эпоха доказывает отсутствие позиционного чтения; канонический base64url (отказ на `=` и `+`); типизированные длины. Тесты не подогнаны, механизм исполняется (счётчики фейкового стора).
- **Отклонения P3-2b (осознанные):** `bootstrap` принимает `&FscpLocalMaterial` (типизировано, без переписывания `agreementScalar32FromBoxSecret`) вместо сырых байт TS; `restore` возвращает `FscpLocalMaterial` (device `None`) вместо пары сырых половин — секреты остаются `Zeroizing`/редактированными, декод переиспользует ядровой кодек; валидация длин строже TS (fail-closed, согласовано с собственным load-путём крейта).
- **Tree:** 63 крейта; `flora-client-fscp` — 24 теста; коммитов нет.
- `P3-2c-1 | bootstrap I/O primitives | teamorouter/deepseek-flash | 67bf0e36-8281-48e3-8dae-dae5be1f8e6c | done | fmt pass; clippy pass; test -p flora-client-fscp 9+7+8+14=38 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | `src/bootstrap.rs`: `publish_agreement_public_key` (`POST` body ровно `{publicKeyBase64}`, deviceUuid не отправляется; device id читается из ответа), `sync_fscp_device_uuid` (асимметрия: нет серверного ключа/несовпадение → soft `Failed`; malformed серверный ключ/сбой стора → `Err`), `restore_from_password_backup` (reuse `FscpOperationError`; restore-step → `Backup{malformed}`; 404 GET → `Transport`)`. 14 новых тестов, включая реальный round-trip `create_key_backup` → restore.
- **Приёмка P3-2c-1 (оркестратор):** payload/response-ключи сверены с TS `apiPutMyE2ePublicKey` (тело без `deviceUuid` при `null`, `readStr` fallback `deviceUuid`/`DeviceUuid`, `publicKeyBase64` из бандла); soft/hard-асимметрия сохранена; `known_backup` короткое замыкание доказано (`backup_calls == 0`); ошибка стора не маскируется под отказ сервера (PUT всё равно выполнен — ассерт). Тесты не подогнаны.
- **Отклонения P3-2c-1:** `sync` persist-ошибка (`EmptyOwner`/стор) → `Err(FscpSyncError::Persist)`, а не soft `{ok:false}` как в TS — осознанное усиление fail-closed; GET-сбой серверного ключа → `Err` (в TS он вне `try` — совпадает).
- **ОТКРЫТЫЙ АРХИТЕКТУРНЫЙ ПУНКТ (`Kdf`-порт недостижим):** kernel `fscp_client::decrypt_key_backup` сам выводит Argon2id (`fscp_crypto::pwhash`); путь backup его не трогает, т.е. `Kdf`-порт из P3-2a на этом пути мёртв. Решение (пользователь/архитектор): (a) добавить в kernel KDF-инжектируемый/async-вариант для выноса тяжёлого KDF в worker (wasm/mobile), либо (b) убрать/переосмыслить `Kdf` из §8.1. Пока не блокирует; не удалял.
- **Tree:** 63 крейта; `flora-client-fscp` — 38 тестов; коммитов нет.
- `P3-2c-2a | bootstrap finalize/retry + dedup + dead-port removal | teamorouter/deepseek-flash | 6fac7e8a-ebe6-48a7-b88b-b6cab93b429e | done | fmt pass; clippy pass; test -p flora-client-fscp 31+7+8+9=55 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | `bootstrap.rs`: `finalize_with_server_pubkey`, `finalize_restored_material`, `publish_local_key_confirmed`, `retry_pending_fscp_operation`, `restore_failure_result`, `FscpBootstrapError<E>` (с `failure_class`/`is_aead_auth_failed`), `FscpServerBundle` (tri-state вместо JS `undefined`), общий `publish_local_key_core`; `resilience.rs`: `FscpRetryContext` (бандл retry-входов, без `#[allow(too_many_arguments)]`)`. +17 тестов.
- **Удалена мёртвая поверхность (решение 2026-11-19):** `Kdf`/`Argon2idParams` удалены из `port.rs` и §8.1 — kernel `decrypt_key_backup` выводит Argon2id сам, потребителя у порта не было. `tests/resilience.rs`: убраны `FakeKdf` и kdf-ассерты из `every_port_is_consulted`; тест классификации переписан на прямое `FscpBackupError::new(KdfFailed, …)` — покрытие классификации (KDF → `Permanent`) сохранено.
- **Отложенное решение (KDF-worker, owner web + security, триггер — wasm-профиль `fscp` в P3-3):** если Argon2id на главном потоке wasm не пройдёт бюджет старта, нужен kernel-вариант `derive/open` с инжектируемым KDF (worker). Тогда порт вводится вместе с потребителем, а не заранее.
- **Дедуп (чище, чем в TS):** `publishLocalKeyConfirmed` и `publish`-ветка `retryPendingFscpOperation` в TS идентичны — одна реализация `publish_local_key_core`, оба энтрипойнта делегируют; эквивалентность зафиксирована двумя тестами (успех и soft-провал).
- **Приёмка P3-2c-2a (оркестратор):** семантика сверена с TS 124–158/286–383/730–816 (mismatch без persist; `server.deviceUuid ?? material.device`; отсутствие device id → `sync_device_uuid`; soft-провал sync → `registration_pending{sync_device_uuid}` с `server_pub_key`; orphan без серверного ключа; `restore_failure_result` — aead→wrong_password, 404→backup_not_found, else transient, с сохранением `material`/`server_pub_key`); throw-пути → `Err`, soft-пропуски → `Ok`; двойной persist в `finalize_restored` → `finalize_with_server_pubkey` — точный паритет TS, оставлен.
- **Tree:** 63 крейта; `flora-client-fscp` — 55 тестов; коммитов нет.
- `P3-2c-2b | resolve decision tree + owner serializer | teamorouter/deepseek-flash | 9c1f1066-9ad6-4f35-bf02-6d09c75c5aae | done | fmt pass; clippy pass; test -p flora-client-fscp 31+7+8+9+18=73 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | создан `src/resolve.rs`: `resolve_fscp_material_on_device` (порт `OwnerSerializer` → critical section), типизированные `FscpE2eState`/`FscpKnownBackup`/`FscpReadSnapshot`, `FscpResolvePorts`/`FscpResolveOptions`/`FscpResolveOutcome`; дерево веток A–D перенесено с TS 435–728 (force-restore / prefer-backup / local / decide+identity); `FscpBootstrapError::RandomSource`. +18 тестов.
- **Проектные решения P3-2c-2b:** owner-сериализация вынесена в порт `OwnerSerializer` (в TS — модульная `Map`, т.е. глобал — запрещён в I/O-free крейте); контракт «взаимная эксклюзия — обязанность хоста» задокументирован, тесты крейта доказывают только вызов-контракт (один `run`, нормализованный owner, тело внутри); snapshot возвращается в `FscpResolveOutcome.reads` вместо out-параметра TS; identity-RNG берётся из уже инжектированного `flora_client::Rng` через blanket `impl SecureRandom for FnMut(&mut [u8])` — тот же единственный платформенный источник (§8.1), без второго генератора.
- **Приёмка P3-2c-2b:** сверено с TS построчно: порядок веток, какие сбои — soft (`restore_failure_result`, `Ok`) vs throw (`Err`), заполнение snapshot на каждом шаге, `has_server_pub_key`/`has_key_backup`/`must_restore`, ветка identity без post-publish GET (ассерт `user_pubkey_calls == 1`), два persist, `backup_not_found` с `failure=not_found`, `needs_restore` с серверным ключом. Отклонения осознанные: `duplicate_material` для soft-путей (FscpLocalMaterial не `Clone`); `non_empty()` (trim) в orphan-проверке — расходится с TS только на whitespace-only серверном ключе (fail-closed).
- **Мелкий долг (поправить в P3-2d):** `FscpBootstrapError::Persist` переиспользуется для сбоя **чтения** при `load` — переименовать вариант в `Storage` (тот же `FscpKeyMaterialError`, семантика read+write).
- **Tree:** 63 крейта; `flora-client-fscp` — 73 теста; коммитов нет.
- **Модель P3-2c-2b:** первая попытка — `opencode/go/deepseek-v4-pro` (Tier A) — отменена пользователем до старта (ничего не записано); перезапуск на `teamorouter/deepseek-flash` по директиве пользователя 2026-11-19.
- `P3-2d-1 | ensureKeyBackupOnServer | teamorouter/deepseek-flash | 2f3b6bd8-eefb-4220-b2f8-7df37f84ea8f | done | fmt pass; clippy pass; test -p flora-client-fscp 31+7+8+9+18+21=94 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | создан `src/sync.rs`: `ensure_key_backup_on_server` + `FscpBackupSkipReason` (12 TS-строк, `as_str`) + `FscpEnsureOutcome`/`FscpEnsureOptions`/`FscpEnsurePorts`; uuid-v4 из инжектированного RNG (без `uuid`-крейта и ambient-RNG); PUT ровно один раз; `FscpBootstrapError::Persist` → `Storage`. +21 тест.
- **Приёмка P3-2d-1:** порядок guard-ов сверен с TS 89–263 (no_password → e2e/locked|frozen → derived → known backup → healthy/kdf/malformed ДО authority → not_authenticated → server pubkey (+publish+re-read) → decode (hard) → mismatch → self-check → build → ONE put; 409→conflict); `backupRevision = existing+1`; `kdf: None` (продакшн-параметры, без тестовой лазейки); тесты на все ветки, `backupKeyId` проверяется как UUIDv4.
- **Отклонения P3-2d-1:** `Classified{state: Missing}` (недостижим) — ревизия из `raw` по спецификации, не по TS; `FscpSyncError::Persist` пока остался (чистка — в следующей части); телеметрия `backup_*` не эмитится (нет FSCP-порта, host-адаптер позже) — задокументировано.
- **Tree:** 63 крейта; `flora-client-fscp` — 94 теста; коммитов нет.
- `P3-2d-2 | syncFscpOnLogin + 2 cleanups | teamorouter/deepseek-flash | ca614add-a734-4edf-bfcb-b311babd32a0 | done | fmt pass; clippy pass; test -p flora-client-fscp 31+7+8+9+18+21+16=110 pass; validator 63; arch-docs 63+2/29; doc-lint 119/0/0/0; purity 3/59/0; fscp-client 345 / fscp-crypto 48 / flora-client 55 без изменений | `sync_fscp_on_login` + `FscpSyncPorts`/`FscpSyncOnLoginOptions`/`FscpSyncOnLoginResult`/`AttemptCounter`; единый `FscpDeadline` на resolve+ensure; ensure-`Err` → `transient_error`/`upload_error` (никогда не `Err`), publish/retry — вне catch (как в TS). +16 тестов.
- **Чистки P3-2d-2:** `FscpSyncError::Persist` → `Storage` (словарь совпал с `FscpBootstrapError::Storage`); `FscpEnsurePorts` без неиспользуемого `storage` + нон-дженерик `FscpEnsureError` с `failure_class` — убрана мёртвая поверхность.
- **Приёмка P3-2d-2:** сверено с TS 265–420 (границы try/catch): resolve-`Err` → жёстко `transient_error` (не `restore_failure_result`); шаги auto-publish/retry-pending/orphan-publish пробрасывают `Err` (в TS вне try); `!ready` → `not_ready`/`transient_error`; skip-upload — без причины; ensure reuse `reads` (memoized reads не повторяются); `attempts` считается сквозь resolve+ensure.
- **P2 blocker 2 закрыт (2026-11-19):** FSCP transport-residual (`bootstrap.test.ts` 8 кейсов, `syncOnLogin.test.ts`) портирован в `flora-client-fscp` — 110 тестов. Обновлены [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §1/§2/§7 (24/25, residual registry закрыт) и [`p2-exit-checklist.md`](p2-exit-checklist.md) §2/§3/§4.
- **Осталось до P2 exit:** только human-пункты — perf-замеры FSCP (device-lab/CI, [`fscp-perf-protocol.md`](fscp-perf-protocol.md) §5) и security sign-off P2-S1/S3/F ([`p2-security-signoff.md`](p2-security-signoff.md)).
- **Отложено (owner web + security):** FSCP-телеметрия (`backup_*`/`login_sync_outcome`) — порт появится с host-адаптером; KDF-worker (kernel `derive/open` split) — при wasm-профиле `fscp`.
- **Tree:** 63 крейта; `flora-client-fscp` — 110 тестов; коммитов нет.

### P2 exit — agent-conducted items — 2026-11-19

- **Перф (блокер 3) — проведён локально.** `flora-client-fscp/benches/fscp_perf.rs` (`harness = false`, `std::time::Instant`, без criterion; warmup 5 / measure 30; один процесс на сценарий) + TS-baseline `products/FSCP/ts/src/fscpPerf.bench.ts` (`npx vitest bench`) + отчёт [`fscp-perf-report.md`](fscp-perf-report.md). Прогнал сам: `cargo bench -p flora-client-fscp --bench fscp_perf` — работает, числа сходятся с отчётом в пределах джиттера. Вердикты (`desktop-local`): ratchet p95 **0.0293 ms ≤ 2 ms → PASS**; все fan-out/backup/restore/device/organizer p95 ≤ TS × 1.10 (max ratio **0.80**) → PASS. Профили `web-mobile-low-end`/`mobile-ref`/`server-ref` — **not measured** (human/CI, протокол §5).
- **Расхождения протокола с реальностью (зафиксированы в отчёте):** (a) настоящего Double Ratchet в FSCP v1 нет — «ratchet step» = per-message вывод ключа v1, сцеплённый на 1000 шагов; (b) `FSCP_ORGANIZER_MAX_ENTITIES = 64`, поэтому сценарий «256 сущностей» не представим — измерен потолок ядра.
- **Новая dev-зависимость (принято):** `uuid` как `[dev-dependencies]` крейта — только для фикстур бенча (тип `Uuid` в API group/organizer); в lock уже был.
- **Security sign-off (блокер 4) — ревизия проведена.** [`p2-security-review-record.md`](p2-security-review-record.md): 7 строк §1 — **6 CONFIRMED, 1 PARTIAL (CSP), 0 REFUTED**; все 8 вопросов §2 разобраны. **Подписи остаются за security reviewer / FSCP owner / web lead** — агент подписей не ставит.
- **Исправлено в досье (§2a erratum):** #3 epoch watermark — «production write выключен до P3-G» **неверно**: `evaluate` не имеет верхней границы (`fscp-core/src/epoch_check.rs:45-55`), сервис коммитит клиентское значение (`flora-messaging/.../fscp_epoch_check.rs:48-58`) → любое аутентифицированное устройство форсит re-unlock остальным (нашёл независимо — подтверждено чтением кода); #6 и #8 — устарели в лучшую сторону (закрыто). Новые находки: medium (epoch watermark DoS), low (BFF-лимитер на клиентском `x-real-ip`), info (auth-гейт проверяет наличие Bearer, а не валидность).
- **P2 exit после этих пунктов:** технические гейты и локальный perf — зелёные; остаётся только human: device-lab перф-профили и подписи P2-S1/S3/F.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-1b — 2026-11-21

- `P3-1b-1 | flora-client-web core profile (wasm adapters + facade) | opencode/go/deepseek-v4.1-flash | in-thread (TeamoRouter wallet 402) | done | fmt pass; clippy -p flora-client -p fscp-crypto -p flora-client-web -p fscp-client -p flora-auth -p flora-parity --all-targets --all-features green; flora-client 43+13+1=57; flora-client-web 7; fscp-crypto 48; fscp-client 345; flora-auth/flora-parity green; cargo check --workspace --all-targets pass; wasm32: default/core/fscp all build (1/33/86 crates); check-client-web-features 3 host + 3 wasm; node --test 29/29; validator 63; doc-lint 121/0/0/0; purity 3/59/0; cargo deny ok | `src/web/{mod,clock,rng,telemetry,transport,outcome,facade}.rs` — порты `Clock`/`Rng`/`Telemetry`/`Transport`/`TransportStream` над `Date.now`/`crypto.getRandomValues`/`console.log`/`fetch`+`ReadableStream`; `crate-type=["cdylib","rlib"]`; профили `default`/`core`/`fscp` (fscp ⊃ core, compile_error на ручной разрыв); `SignalsCore` — единственный wasm-экспорт (один attempt → JSON исхода)`
- **Найден и исправлен реальный баг transport-ядра:** `flora-client/src/stream.rs` декодировал каждый чанк отдельным `str::from_utf8`, поэтому многобайтный символ, разрезанный границей `fetch`-чанка, давал `Protocol`/`Fatal` и навсегда останавливал realtime. Введён приватный `Utf8Decoder` с семантикой `TextDecoder { stream: true }`: неполный хвост переносится в следующий чанк, невалидная последовательность по-прежнему fail-closed. Два регрессионных теста (`a_multibyte_character_split_across_chunks_is_decoded`, `a_stream_ending_mid_character_reconnects_instead_of_failing`) **проверены на старом коде: падают оба** (подмена `stream.rs` из HEAD, 11 pass / 2 fail), на новом — зелёные.
- **Паритет с TS по обрыву посреди символа (решение):** `connectSignalsStream` никогда не флашит `TextDecoder`, т.е. обрыв тела между lead/continuation-байтами — это обычное закрытие с реконнектом, а не ошибка. Первая редакция фикса классифицировала хвост как `Protocol` (=fatal); исправлено на clean EOF (`Ok(None)`), иначе потеря связи убивала бы realtime навсегда. Тест (c) фиксирует именно реконнект, не fatal.
- **Корневое исправление wasm-сборки вместо обхода purity-гейта:** `getrandom` появлялся через default-фичи `argon2` (`rand` → `password-hash/rand_core` → `rand_core/std` → `getrandom`) и `chacha20poly1305` (default `getrandom`). Оба потребителя (`fscp-crypto`, `flora-auth`) используют только `hash_password_into` и явные nonce, поэтому в корневом `Cargo.toml` выставлено `default-features = false, features = ["alloc"]` — ambient OS RNG исчез из графа (purity 3/59/0), необходимость в target-ребре `getrandom/js` отпала. Отклонена альтернатива «разрешить `getrandom` в purity-гейте».
- **`uuid` на wasm:** `uuid` 1.x ставит `compile_error!` на `wasm32-unknown-unknown` без одного из `js`/`rng-getrandom`/`rng-rand` независимо от реально используемых версий (workspace включает `v7`). В `flora-client-web` добавлено `[target.'cfg(target_arch = "wasm32")'.dependencies] uuid = { workspace = true, features = ["js"], optional = true }` и `dep:uuid` в профиль `fscp` — `core` остаётся без `uuid` (проверено `cargo tree -i uuid`: пусто). Карта фич в `tools/check-client-web-features.mjs` и её тесте обновлена; `WASM_PROFILES` теперь 3, `WASM_BLOCKED_PROFILES` пуст (getrandom-блокер снят).
- **Точность документации слайса:** `/api/auth/signals/stream` обслуживает `flora-api` за `Extension<CurrentUser>` (Bearer), а TS `authFetch` шлёт Bearer, не cookie. Комментарий фасада утверждал обратное; исправлено: `core` token-free и в этом слайсе выполняет неаутентифицированный transport, заголовок авторизации подаёт shell.
- **Открытые пункты для `P3-1b-2` (веб-cutover):** (a) источник `Authorization: Bearer` для wasm-transport (shell/BFF; core остаётся token-free); (b) `NEXT_PUBLIC_REALTIME_API_BASE_URL` — Rust-transport не имеет base-url seam, `SignalsRequest::path()` относительный; (c) `DroppingSink` → реальная доставка сигналов в JS-слой; (d) legacy-флаг и rollback ≤5 мин с evidence; (e) `drop`-точка: обрыв посреди кадра теряет незавершённое событие — покрывается resync, зафиксировано тестом.
- **Модель:** `spawn_agent` не использовался — TeamoRouter отдаёт 402 (пустой кошелёк), работа сделана в треде на оркестраторе `opencode/go/deepseek-v4.1-flash`.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-1b-2 — 2026-11-21

- `P3-1b-2a | browser artifact pipeline + wasm transport surface | opencode/go/deepseek-v4.1-flash | in-thread (TeamoRouter 402) | done | fmt/clippy green; flora-client 43+14+1=58; flora-client-web 10; wasm32 core/fscp build (33/86 crates); check-client-web 3+3; node --test 29/29; Web typecheck pass; Web lint 0 errors/148 warnings (baseline); Web tests 165/165 (baseline 154 + 11); root `npm run ci` green; validator 63; doc-lint 121/0/0/0; purity 3/59/0; cargo deny ok | `flora-client`: `SseEventSink` + `run_attempt_events` (сырые `(eventName,data)` в хост, `run_attempt` остаётся типизированным входом; общий `run_attempt_with` — одна FSM); `flora-client-web`: `FetchTransport` с общим `Rc<RefCell<FetchConfig>>` (base URL + полный `Authorization`-заголовок от shell), `SignalsCore::{setBaseUrl,setAuthorization}` (camelCase JS), `runAttempt(onEvent)` → JSON-исход; `apps/Web/scripts/build-flora-client-wasm.ts` (cargo release + `wasm-bindgen --target web` → `public/flora-client/`, gitignored); `apps/Web/lib/realtimeWasm.ts` — загрузчик глея, `parseWasmAttemptOutcome`, `connectSignalsStreamWasm`/`connectSignalsStreamAuto` (флаг + автофолбэк); `dispatchSignalsSseEvent` экспортирован из `@flora/client-core` — один парсер на вид события остаётся в TS`
- **Решение по мосту (без дублирования модели):** Rust отдаёт сырые SSE-события, TS-парсеры `connectSignalsStream` не тронуты — wasm-транспорт не может разойтись с моделью, которую потребляет дашборд. Отвергнут вариант с `Serialize` на `RealtimeSignal` (потребовал бы camelCase-переименований и второго источника правды).
- **Cutover тёмный (default OFF):** `NEXT_PUBLIC_FLORA_REALTIME_WASM=1` включает wasm; без флага работает прежний TS-путь. Флаг включён → `loadSignalsCore()` не нашёл артефакт/`Window` → `connectSignalsStreamAuto` **сам** стартует legacy-поток (доказано тестом, `onFallback` один раз). Rollback = снять переменную окружения (или удалить `public/flora-client/`) — без изменения кода.
- **Артефакт проверен:** `wasm-bindgen-cli 0.2.126` (ровно версия крейта, установлен локально), `flora_client_web_bg.wasm` 97,611 B + глей 20,765 B; Node-смоук: экспорты `SignalsCore,default,initSync`, методы `setBaseUrl/setAuthorization/runAttempt` — функции, конструктор без `Window` бросает `flora-client-web: the core profile needs a browser Window (fetch/crypto/console)` (не паникует). Найдено и исправлено по ходу: `run_attempt` экспортировался в JS как snake_case — добавлен `#[wasm_bindgen(js_name = runAttempt)]`.
- **Токен:** shell (`useDashboardRealtime`) перед каждой попыткой делает `ensureFreshAccessToken()` и передаёт `Bearer <token>`; Rust не интерпретирует схему и не хранит материал (§8.1 token-free). 401 посреди потока → попытка завершается, реконнект заново получает токен; это слабее TS-«refresh + один replay» внутри `authFetch`, зафиксировано как долг P3-2 (`W2b2`).
- **Разрез P3-1b-2:** сделана `2a` (пайплайн + поверхность транспорта + коннектор + флаг, проверяемо гейтами); `2b` — включение флага на живом стенде и browser-проверка реконнекта/resync, что требует Postgres + `flora-api` + логина и здесь не выполнялось. **Непроверенный путь:** реальный SSE через wasm в браузере (флаг ON) — primary, fallback, resync; проверять Playwright при доступном dev-стеке.
- **Мелкое (docs):** `apps/Web/eslint.config.ts` игнорирует `public/flora-client/**` (сгенерированный артефакт больше не даёт 2 warning-а); `predev`/`prebuild` скрипт **не** запускают — сборка wasm явная (`tsx ./scripts/build-flora-client-wasm.ts`), чтобы checkout без Rust-тулчейна оставался рабочим.
- **Паритет реконнекта (важно):** TS `connectSignalsStream` никогда не останавливает цикл на «постоянной» ошибке — он переподключается с `min(30s, 1s·2^n)`. Wasm-коннектор делает то же: `fatal`/неизвестный исход/JS-throw → `onError` один раз + bounded backoff; счётчик сбрасывается на первом событии попытки. Иначе 401 (протухший токен) навсегда убивал бы realtime до перезагрузки страницы. Тест: `reports a fatal outcome but keeps the reconnect loop alive (TS parity)`.
- **Браузерный прогон (2026-11-21, Chromium/Playwright, без бэкенда):** одноразовый harness (статика + scripted SSE на `127.0.0.1:4399`, удалён после прогона) — артефакт загружен, `SignalsCore` собран, `setBaseUrl`/`setAuthorization` применены (сервер видел `Bearer wasm-test` в обоих запросах). Попытка 1: `connected` с `connectionId:"c😀"`, у которого `F0 9F` и `98 80` пришли разными чанками → событие доставлено целиком (фикс UTF-8 подтверждён в браузере), затем `read`; EOF → `reconnect attempt=2 after_ms=989 resync=true`. Попытка 2: `connected c2` + `presence`; EOF → `attempt=3 after_ms=816 resync=true`. Телеметрия ядра в консоли: `connecting/connected/disconnected(eof, 418 ms и 156 ms)/reconnect`; jitter из реального `crypto.getRandomValues` (989/816 в диапазоне 750–1250). **Next-рантайм:** `next dev --webpack` с `NEXT_PUBLIC_FLORA_REALTIME_WASM=1` — глей отдаётся с `application/javascript`, wasm с `application/wasm` (97 603 B), модуль импортируется и `SignalsCore` конструируется под origin приложения (`setBaseUrl/setAuthorization/runAttempt` — функции); других ошибок, кроме HMR-WebSocket (артефакт Playwright-сети), нет. **Осталось непроверенным:** путь через `useDashboardRealtime`/`connectSignalsStreamAuto` в Next с живым `flora-api` и логином (нужны Postgres + сессия).
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-2 — 2026-11-21

- `P3-2a | auth/session state machine + native token ports | opencode/go/deepseek-v4.1-flash (Tier A по плану — deepseek-v4-pro; in-thread, TeamoRouter 402) | done | fmt pass; clippy -p flora-client --all-targets --all-features green; test -p flora-client 43+14=57 (default) и 43+18=61 unit (+4 tokens) с `--features native-session`; integration 14; doctest 1; check --workspace --all-targets pass; validator 63; doc-lint 121/0/0/0; purity 3/59/0; cargo deny ok; check-client-web-features 3+3 и `node --test` 33/33 (self-test 11) | `flora-client/src/session/{mod,state,controller,tokens}.rs`: token-free `SessionMeta`/`SessionState` (Anonymous / TwoFactorPending{error} / Authenticated(meta)), `SessionController<C: Clock>` с переходами login/2FA/refresh/sign-out и **single-flight** `begin_refresh` (NotAuthenticated/AlreadyInFlight), `needs_refresh(skew)`; native-only (feature `native-session`) `SessionTokens` (zeroize + redacted Debug), `TokenStore` (load/store/clear + `TokenStoreError::Unavailable`), `SessionTransport`/`BearerSessionTransport`; mock OS-secure-store fixture в тестах`
- **Решение: ядро не парсит auth-wire.** `SessionMeta` собирает адаптер из своего типизированного DTO (`expiresAt` → epoch ms); в крейт не добавлен второй генератор/парсер контрактов, поэтому drift с `artifacts/contracts/auth` невозможен. `token_type` в состояние не попадает — это свойство запроса, а не сессии.
- **Токены изолированы фичей, а не соглашением.** `TokenStore`/`SessionTransport`/`SessionTokens` компилируются только с `native-session`; `flora-client-web` её не включает. Гейт: `tools/check-client-web-features.mjs` теперь читает `cargo tree --edges features` для wasm-`core` и падает на `flora-client feature "native-session"` (`FORBIDDEN_CLIENT_FEATURES`), плюс self-test и 4 node-теста. Это машинное доказательство пункта «wasm не видит access/refresh».
- **Семантика refresh (сверена с TS `sessionCoordinator`):** `Transient` сохраняет сессию и старую экспирацию (сеть/429/5xx не разлогинивают); `Unauthorized` → `Anonymous`; `abandon_refresh` освобождает слот по дедлайну хоста, не трогая сессию; `sign_out` сбрасывает и сессию, и слот.
- **Найденный разрыв (существующий, не внесён этой волной):** `apps/Web/lib/sessionStore.ts` держит `flora_access_token`/`flora_refresh_token` в `localStorage`, тогда как `documents/security/token-lifecycle.md` §2 требует «web-токены только в `__Host-` cookies». Refresh уже переведён BFF в HttpOnly (`floraApiProxy`), access — нет. Owner: web lead + P4/W7a (`flora-api` browser-facing Bearer-only + browser-path isolation). Без этого cutover TS UI на token-free wasm создал бы второй auth edge (нарушение INV-32).
- **Разрез P3-2:** `2a` (state machine + порты + доказательство token-free, проверяемо гейтами) — сделано. `2b` (**веб-cutover TS UI**) — заблокирован до P4/W7a: SSE идёт мимо BFF (nginx → `flora-api`, Bearer), поэтому cookie-only auth сломает realtime; план сам относит browser-path isolation к P4. Реальные login/refresh/2FA e2e и security sign-off — human/CI (нужен живой стек).
- **Отложено осознанно:** порты `AuthApi` (login/refresh/logout) не вводились — потребителя нет до первого адаптера (`flora-client-ffi` W9a / Rust shell); правило «порт появляется с потребителем» (как с удалённым `Kdf`). `session.meta` persistence — P3-4 (`StateStore`/`ClientStateEnvelope`).
- **Модель:** Tier A-часть выполнена в треде на оркестраторе (`opencode/go/deepseek-v4.1-flash`), подстановка из-за пустого кошелька TeamoRouter записана.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-7 — 2026-11-21

- `P3-7 | epoch check — client half | opencode/go/deepseek-v4.1-flash (in-thread; TeamoRouter 402) | done | fmt pass; clippy -p flora-client-fscp -p flora-client-api-contracts --all-targets -D warnings green; test -p flora-client-fscp 31+5+7+8+9+18+21+16=115 (было 110); test -p flora-client-api-contracts 6; cargo check --workspace --all-targets pass; validator 63; architecture-docs 63+2/29; doc-lint 121/0/0/0 | `flora-client-fscp/src/epoch.rs`: `check_fscp_epoch(api, FscpClientEpoch) -> Result<FscpEpochOutcome, FscpEpochError>` поверх нового 6-го метода порта `E2eApi::check_fscp_epoch`; wire — generated `FscpEpochCheckRequest/Response` (не hand-mirror); `tests/epoch.rs` (5 кейсов)`
- **Форма исхода:** `ReUnlockRequired { current_epoch, current_sequence }` — **значение, не ошибка**: вызывающий обязан пройти re-unlock + key-backup restore, и «тихий reset» в типах не представим (`client-state-envelope.md` §6). Транспортный сбой — отдельный вариант `Transport(TransportError)` для обычной классификации; несоответствие контракту (нет `reUnlockRequired`, unknown field, отрицательный счётчик) — `Malformed`, а не «принято».
- **Новое ребро `flora-client-fscp → flora-client-api-contracts`** (первый потребитель generated epoch-DTO): добавлено в `[flora_client_adjacency]` и §8.1 ([`next-architecture.md`](../../next-architecture.md) строки крейта и правила зависимостей). `fscp-client` по-прежнему не зависит от `flora-client-api-contracts`.
- **Осознанно не включено в `sync_fscp_on_login`:** в FSCP v1 нет клиентского счётчика применённой последовательности (он принадлежит `fscp.session` envelope, P3-4). Отправка константы заставила бы сервер требовать re-unlock на каждом входе после того, как любое устройство сдвинет watermark, а security-review уже зафиксировал отсутствие верхней границы watermark (medium: DoS на все устройства). Функция вызывается shell-ом там, где есть реальный счётчик; маршрут `/api/fscp/epoch-check` (auth/CSRF/rate-limit) уже существует с P2-S3.
- **Проверка контракта в тестах:** тело запроса ровно `{"lastEpoch":7,"lastSequence":42}`, без лишних полей; 5 fake-ов `E2eApi` в тестах обновлены новым методом.
- **Остаётся:** shell-вызов epoch-check в login-пути — после P3-4 (счётчик в `fscp.session`); верхняя граница watermark — owner security + messaging; security sign-off — human.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3a — 2026-11-21

- `P3-3a | minimal ClientStateEnvelope + StateStore (W2c1a foundation) | opencode/go/deepseek-v4.1-flash (in-thread; Tier A по плану) | done | fmt pass; clippy -p flora-client-state --all-targets -D warnings green; test -p flora-client-state 5+8+2=15; cargo check --workspace --all-targets pass; wasm checker 3 host + 3 wasm (default/core/fscp); validator 63; architecture-docs 63+2/29; doc-lint 121/0/0/0; purity 3/59/0; cargo deny ok | `flora-client-state/src/envelope.rs`: `Aead` (aes256-gcm 12 B / xchacha20-poly1305 24 B), `ClientStateEnvelope` (camelCase, kind wire-строка, строгая длина nonce), `aad(account_id, profile_id)`, `check_version`, `accept_write` (монотонный revision, kind-slot, unknown-newer fail-closed); `src/store.rs`: порт `StateStore` (read/write/remove, `Error: From<EnvelopeError>`) и контракт «accept_write выполняет адаптер атомарно»`
- **Что это закрывает:** минимальный writer, на который опирается shadow import `<origin>.shadow.v1` (P3-3b): формат, AAD и правило revision. Keyring (`ClientStateKeyMeta`, MAC, KEK→DEK, rotation, write limit) — P3-4, как и планировалось; ни одного key-байта в крейте нет (AEAD выполняет адаптер).
- **Решение (implementation note, внесено в спеку §4):** ширина length-префикса AAD — `u32` BE; `revision` — голый `u64` BE, `version` — `u16` BE (`len=2`). Rev 20 оставлял ширину открытой; зафиксирована, чтобы web/native фикстуры совпадали. Golden-тест собирает ожидаемые байты независимо от кода.
- **AAD привязывает namespace:** тест доказывает, что другой `account_id` или другой `profile_id` (`social.web.v1` vs `social.shell.v1`) даёт другой AAD, а `revision` входит в AAD; envelope несёт только header+ciphertext, identity приходит из storage namespace.
- **Revision-дисциплина:** `accept_write` отклоняет equal и lower revision (`StaleRevision`), `KindMismatch` при записи не в свой slot, `UnsupportedVersion` для `version == 0` и `> CURRENT_ENVELOPE_VERSION` (fail closed без перезаписи). Контракт порта требует применять правило внутри `write` — иначе две вкладки теряют гонку.
- **Зависимости:** `flora-client-state` остался без workspace-рёбер (§8.1 «только внешние»): добавлены `serde` + `thiserror`, `serde_json` — dev-only.
- **Остаётся для P3-3b:** web-адаптер (IndexedDB + WebCrypto), shadow-import legacy TS-состояния, TS fallback-флаг, canary-пороги (owner/date — human), browser-фикстуры.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3b — 2026-11-21

- `P3-3b | shadow import planner (legacy → fscp.* payloads) | opencode/go/deepseek-v4.1-flash (in-thread; Tier A по плану) | done | fmt pass; clippy -p flora-client-fscp-state --all-targets -D warnings green; test -p flora-client-fscp-state 5+9=14; cargo check --workspace --all-targets pass; wasm checker 3+3 (fscp 86 крейтов, uuid/js жив); validator 63; architecture-docs 63+2/29; doc-lint 121/0/0/0; purity 3/59/0 | `flora-client-fscp-state/src/import.rs`: `plan_shadow_import(ShadowImportInput) -> ShadowImportPlan` (шаги profile → keyBackup → session), `existing_import_decision` (no-op/fail-closed), типизированные payloads `LegacyKeyBackupMigration`/`LegacySessionMigration`; owner guard; `migration_id = uuidv5(account|kind|canonical payload)`; 9 тестов на фикстуры `legacy-state-migration.md` §3 (profile-only, foreign-owner, empty, determinism, key-backup+session, cross-account id, idempotency)`
- **Решение: `migration_id` — поле шага, а не только payload.** Спека кладёт id внутрь payload, но payload `fscp.profile` — это сам `FscpProfileRecord` (без id), поэтому id живёт в `ShadowImportStep` и в non-secret маркере; у keyBackup/session он дополнительно внутри payload, как в §2. Дедуп/повтор — по `existing_import_decision` (same → `NoOp`, other → `ForeignSource`, fail closed).
- **Id контент-адресный:** `uuidv5(account | kind | canonical JSON payload)`. Повторный прогон с неизменным источником даёт тот же id (тест `the_plan_is_deterministic`); изменённый источник даёт другой id → `ForeignSource`, как требует §2.2 («чужой источник»), — это осознанный fail-closed, а не перезапись.
- **Ciphertext не копируется:** payload `fscp.keyBackup` собирается из `KeyBackupPayload` + `KeyBackupPlaintext` без `ciphertextBase64Url`/`aead`/`userUuid`; тест проверяет и отсутствие полей, и отсутствие строки ciphertext в JSON. `fscp.session` — плоский список `(conversationUuid, conversationKeyBase64Url, ratchetStateBase64Url, status)` в порядке backup-а (включая retired-эпохи), без переинтерпретации.
- **Owner guard:** `account_id = trim().to_lowercase()` нормализуется в плане; legacy-тег сравнивается в нормализованной форме; пустой account — `InvalidAccount`; чужой тег — `ForeignOwner` до любых шагов (источник не трогается).
- **Остаётся (P3-3c):** web-адаптер `StateStore`+AEAD (IndexedDB/WebCrypto), драйвер для чтения vault/LS/flat и server backup, TS fallback-флаг, browser-фикстуры (`healthy-vault`, `sealed-vault`, `torn-write`, `two-tabs`, …), canary-пороги (FSCP+security owner, human). Production envelope write по-прежнему выключен: план не пишет.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-1 — 2026-11-21

- `P3-3c-1 | AeadAdapter port + seal/open orchestration | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-state --all-targets -D warnings green; test -p flora-client-state 5+8+2+6=21; cargo check --workspace --all-targets pass; wasm checker 3+3; validator 63; doc-lint 121/0/0/0 | `flora-client-state/src/aead.rs`: порт `AeadAdapter` (opaque `Key`, RPITIT-асинхронный), `EnvelopeHeader`, `seal`/`open` (header+AAD+nonce/slot/version проверки до AEAD), `StateError{Envelope, Adapter}`; 6 тестов`
- **Найден и исправлен дефект дизайна до появления адаптера:** WebCrypto — promise-only (`crypto.subtle.*`), поэтому синхронный порт сделал бы веб-адаптер невозможным. `AeadAdapter::seal/open` переведены на `-> impl Future` (тот же I/O-free стиль, что `Transport`), `seal`/`open` стали `async fn`; тесты гоняются рукописным executor'ом. Крейт по-прежнему без async-рантайма.
- **Имя порта:** спека называет роль `Aead` (`client-state-envelope.md` §4), но `Aead` уже занят on-disk тегом (`aes256-gcm`/`xchacha20-poly1305`), поэтому трейт — `AeadAdapter`; в док-комментарии связь зафиксирована.
- **Что оркестрация не отдаёт адаптеру:** nonce, AAD и header строит она; тест доказывает, что адаптер получает ровно `envelope.aad(account, profile)`. Кросс-account/кросс-origin чтение, подмена `revision` и tamper ciphertext падают на AEAD; чужой slot, битая длина nonce и future-version падают **до** адаптера (`Envelope`-вариант), т.е. площадка не вызывается зря.
- **MAC-порт не вводился:** потребителя нет до `ClientStateKeyMeta` (P3-4) — то же правило, что с удалённым `Kdf`.
- **Остаётся (P3-3c-2):** `WebCryptoAead` (AES-GCM, non-extractable `CryptoKey`) и `IdbStateStore` в `flora-client-web` (профиль `fscp`), драйвер shadow-import (vault/LS/flat + server backup), TS fallback-флаг, browser-прогон фикстур. Canary-пороги — human (FSCP + security).
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-2 — 2026-11-21

- `P3-3c-2 | WebCrypto AEAD adapter (fscp profile) | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-state -p flora-client-web -p flora-client-fscp-state --all-targets --all-features green; test -p flora-client-state 21; flora-client-web 10; cargo check --workspace --all-targets pass; wasm checker 3+3 (feature map обновлён); node --test 33/33; validator 63; architecture-docs 63+2/29; doc-lint 121/0/0/0 | `flora-client-web/src/web/state.rs` (`#[cfg(feature = "fscp")]`): `WebCryptoAead` — `AeadAdapter` над `crypto.subtle` AES-256-GCM (non-extractable `CryptoKey`, `tagLength` 128, AAD = golden envelope AAD), `generate_aes_gcm_key`, `WebCryptoError`, экспорт `stateAeadSelfCheck`; `thiserror` сделан optional и добавлен в профиль `fscp``
- **Браузерный прогон (Chromium/Playwright, fscp-артефакт):** экспорты `SignalsCore, default, initSync, stateAeadSelfCheck`; self-check вернул `{"plaintextMatches":true,"wrongAadRejected":true,"extractable":false,"nonceLen":12}` — seal/open через WebCrypto работает, чужой AAD отвергается, ключ **non-extractable**, nonce 12 байт. Harness удалён, `core`-артефакт пересобран.
- **Гейт профиля сохранён:** модуль виден только в `fscp`; `thiserror` не попал в `core`/`default` (проверено `check-client-web-features` и его 33 тестами). Экспорт `stateAeadSelfCheck` — domain-export профиля `fscp`; в production entry (P4) он исключается allowlist-ом, как и остальные доменные экспорты.
- **Остаётся (P3-3c-3):** `IdbStateStore` (IndexedDB, хранение `CryptoKey` структурным клонированием), `applyShadowImport` (чтение существующих envelope + `existing_import_decision` + seal + write), TS-драйвер legacy-источников (vault/LS/flat + server backup), fallback-флаг, browser-фикстуры §3 (`healthy-vault`, `sealed-vault`, `torn-write`, `two-tabs`, `shadow-discard`). Canary-пороги — human.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-3 — 2026-11-21

- `P3-3c-3 | apply_shadow_import orchestration | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-fscp-state --all-targets -D warnings green; test -p flora-client-fscp-state 14 unit + 4 integration; cargo check --workspace --all-targets pass; validator 63; doc-lint 121/0/0/0 | `flora-client-fscp-state/src/shadow.rs`: `apply_shadow_import(store, aead, key, plan, options, nonces)` — read → decrypt → recover stored `migration_id` → `existing_import_decision` → seal revision 1 → write; `ShadowWriteOptions`, `ShadowImportApplied`, `ShadowImportApplyError`; `tests/shadow_apply.rs` (4 кейса)`
- **Idempotency без маркера:** `migration_id` восстанавливается из **расшифрованного** payload-а; для `fscp.profile` он пересчитывается из сохранённого record (payload не несёт id) — то есть non-secret маркер нужен только для UI-статуса, а решение принимается по содержимому.
- **Доказано тестами:** первый прогон пишет все 3 kind-а с `revision=1` и одним DEK; второй — `NoOp` по всем и **не тянет nonce**; чужой аккаунт не может прочитать/перезаписать (AAD reject, 0 записей); чужой сохранённый profile → `ForeignSource`, 0 записей. Torn-write безопасен по построению: записанные kind-ы при повторном прогоне дают `NoOp`.
- **Минимальный writer:** один shadow-DEK на все kind-ы (`ShadowWriteOptions.key_id`); per-kind DEK — P3-4 keyring. `nonces(len)` — инъекция CSPRNG (в крейте нет ambient RNG).
- **Остаётся (P3-3c-4):** `IdbStateStore` (IndexedDB, `CryptoKey` структурным клонированием) + wasm-фасад `applyShadowImport` + TS-драйвер legacy-источников + fallback-флаг + browser-фикстуры §3. Canary-пороги — human.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-4 — 2026-11-21

- `P3-3c-4 | planner JSON boundary for the driver | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-fscp-state --all-targets -D warnings green; test -p flora-client-fscp-state 16 unit + 4 integration; cargo check --workspace --all-targets pass; doc-lint 121/0/0/0 | `plan_shadow_import_json(&Value)` + `plan_to_json` — вход `{accountId, profileId, legacyOwner?, profile?, keyBackup?: {payload, plaintext}}` (закрыт на unknown fields), выход `{accountId, profileId, steps[]}` для wasm-writer; 2 теста`
- **Зачем:** веб читает legacy-источники сам (sealed vault / `localStorage` / flat keys / расшифрованный server backup), а решение, что писать, остаётся в Rust. Граница — один JSON-вызов, без I/O.
- **ОСТАЁТСЯ ДЛЯ P3-3c-5 (следующая сессия, нужен браузер):**
  1. `IdbStateStore` в `flora-client-web` (`fscp`): IndexedDB DB `flora-client-state`, store per profile namespace; хранит `ClientStateEnvelope` и `CryptoKey` (structured clone; raw export запрещён).
  2. wasm-фасад `applyShadowImport(planJson, accountId, profileId)` → `plan_shadow_import_json` уже есть, осталось связать с `apply_shadow_import` + `WebCryptoAead` + `IdbStateStore`, вернуть `{written[], alreadyImported[]}`.
  3. TS-драйвер `apps/Web/lib/fscp/shadowImport.ts`: чтение vault (`flora-fscp-vault`) / LS / flat, server backup через существующий `keyBackup`-путь, Web Locks `flora-fscp-import`, флаг `NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT`, маркер `flora.fscp.legacyImport.v1.<account_id>`.
  4. Browser-фикстуры §3: `healthy-vault`, `sealed-vault`, `torn-write` (обрыв между kind-ами → повторный прогон завершает), `two-tabs` (второй — no-op), `shadow-discard`, `legacy-flat-foreign-owner`; плюс прогон через Playwright на странице с IndexedDB.
  5. Canary-пороги и подписи — human (FSCP + security).
- **Tree:** 63 крейта; коммитов нет.
- **P3-3c-4 addendum:** `ShadowImportApplied::to_json()` — `{written:[kind], alreadyImported:[kind]}` с wire-именами kind-ов (фасад не маппит варианты). Гейты: fmt; test `flora-client-fscp-state` 16+4; clippy `-D warnings`.
- **Состояние сессии (2026-11-21, конец контекста):** P3-1b (1+2a), P3-2a, P3-7, P3-3a/b/c1/c2/c3/c4 — приняты по гейтам, журнал полный. Открыто только P3-3c-5 (IndexedDB store + wasm-фасад `applyShadowImport` + TS-драйвер + browser-фикстуры) и human-пункты (canary, подписи). Коммитов нет.
- **P3-3c-5 дизайн зафиксирован:** [`p3-3c5-idb-state.md`](p3-3c5-idb-state.md) — схема IndexedDB (`flora-client-state`, stores `envelopes`/`keys`, ключи `${profileId}\0${kind}` и `${profileId}\0${kind}\0${keyId}`), контракт фасада `applyShadowImport`, драйвер (lock `flora-fscp-import`, флаг, маркер, порядок источников), маппинг фикстур §3, границы (без per-kind DEK/MAC — P3-4). Код не писался осознанно: IndexedDB требует браузерной отладки, а сессия на пределе контекста; начинать непроверенный крипто/сторедж-код нельзя. doc-lint 122/0/0/0.

### Wave P3-3c-5 — 2026-11-21

- `P3-3c-5 | IdbStateStore + browser check | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-web --all-targets --all-features -D warnings green; test -p flora-client-web 10; cargo check --workspace --all-targets pass; wasm checker 3 host + 3 wasm; node --test 33/33; validator 63; doc-lint 122/0/0/0 | `flora-client-web/src/web/state_store.rs` (`fscp`): `IdbStateStore` (DB `flora-client-state`, stores `envelopes`/`keys`, ключи `${profileId}\0${kind}`), `RequestFuture` над `IdbRequest`, `open` с `onupgradeneeded`, `StateStore::{read,write,remove}`; экспорт `stateStoreSelfCheck``
- **Браузерный прогон (Chromium/Playwright):** `stateStoreSelfCheck` → `{"revision":1,"plaintextMatches":true,"staleRejected":true,"removed":true}`, БД `flora-client-state` создана; экспорты `…, stateAeadSelfCheck, stateStoreSelfCheck`. То есть в браузере проверены: WebCrypto seal/open, запись/чтение envelope, отказ на равный `revision` (`StaleRevision`), удаление.
- **Найдено гейтом и исправлено:** `serde_json` был неопциональным и попал в `default`-профиль — гейт `check-client-web-features` упал (`default must link only flora-client-web`). Сделан optional и включён в `fscp` (`dep:serde_json`); карта фич и тест обновлены.
- **Отклонение от дизайна (осознанно):** `IdbStateStore::write` использует два транзакции (read, затем put) вместо одной — IndexedDB авто-коммитит транзакцию при возврате в event loop, а `.await` между `get` и `put` делает именно это. Гонка закрыта сверху: Web Lock `flora-fscp-import` + строгая монотонность `revision` (`accept_write`). Записано в doc-комментарий модуля.
- **Остаётся (P3-3c-6):** wasm-фасад `applyShadowImport(inputJson)` (нужен `plan_from_json` в `flora-client-fscp-state`), DEK-хелпер в store `keys`, TS-драйвер (vault/LS/flat + backup, lock, флаг, маркер) и браузерные фикстуры §3. Canary-пороги и подписи — human.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-6 — 2026-11-21

- `P3-3c-6 | applyShadowImport facade | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy -p flora-client-web -p flora-client-fscp-state --all-targets --all-features -D warnings green; test `flora-client-fscp-state` 16+4, `flora-client-web` 10; wasm checker 3+3; validator 63; doc-lint 122/0/0/0 | `flora-client-fscp-state` `plan_from_json` (типизированный план из driver-JSON); `flora-client-web` `IdbStateStore::load_or_create_dek` (non-extractable ключ в store `keys`, structured clone) + wasm-фасад `applyShadowImport(inputJson)` (план → store → WebCryptoAead → `apply_shadow_import` → `ShadowImportApplied::to_json()`)`
- **Браузерный прогон (Chromium/Playwright):** экспорты `SignalsCore, applyShadowImport, default, initSync, stateAeadSelfCheck, stateStoreSelfCheck`; первый вызов → `{"written":["fscp.profile"],"alreadyImported":[]}`, второй → `{"written":[],"alreadyImported":["fscp.profile"]}`; в IndexedDB ключ `social.web.shadow.v1\0fscp.profile` — namespace-изоляция по дизайну. Идемпотентность доказана end-to-end: TS-JSON → Rust planner → IndexedDB + WebCrypto → повторный no-op.
- **Осталось до P3-3 exit:** TS-драйвер `apps/Web/lib/fscp/shadowImport.ts` (vault/LS/flat + server backup, Web Lock `flora-fscp-import`, флаг `NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT`, маркер) и browser-фикстуры §3 (`torn-write`, `two-tabs`, `key-backup-kdf-failed`, `shadow-discard`). Canary-пороги и подписи — human.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-3c-7 — 2026-11-21

- **Модель-директива:** `teamorouter/deepseek-flash` недоступен (HTTP 402, пустой кошелёк), подстановка — `opencode/go/deepseek-v4.1-flash` (in-thread). Записано по требованию сессии.
- `P3-3c-7 | shadow import driver + browser fixtures | opencode/go/deepseek-v4.1-flash (in-thread) | done | fmt pass; clippy --workspace --all-targets -D warnings green; test `flora-client-state` 21, `flora-client-fscp-state` 16+4, `flora-client-web` 10, `flora-client-fscp` 31+…; cargo check --workspace --all-targets pass; wasm checker 3+3 (fscp 86 крейтов); node --test 33/33; purity 3/59/0; validator 63; architecture-docs 63+2/29; doc-lint 122/0/0/0; cargo deny ok; apps/Web typecheck pass, lint 0 errors/148 pre-existing warnings, test 176/176 | `apps/Web/lib/fscp/legacySources.ts` (read-only парсеры owner/LS/flat, общие со `storage.ts`); `apps/Web/lib/fscp/shadowImport.ts` (флаг, Web Lock `flora-fscp-import`, маркер, vault→LS→flat, key-backup через `msgGetKeyBackup`+`decryptKeyBackup`, `discardFscpShadowImport`); `flora-client-web` экспорт `planShadowImport`; `shadowImport.test.ts` (11 кейсов)`
- **Драйвер не дублирует решение:** план/`migration_id` считает Rust; драйвер вызывает `planShadowImport` (только для kinds/migrationId маркера) и `applyShadowImport` (запись). `planShadowImport` — тонкая обёртка над принятым `plan_shadow_import_json`, формат входа/выхода `apply_shadow_import` не менялся.
- **Порядок источников и fail-closed:** sealed vault → LS profile → flat; vault недоступен (IDB) — падение вниз, но существующий sealed blob, который не открылся, — `malformed-profile` без перезаписи (invariant 1 §1 legacy-state-migration). Чужой owner tag — `skipped/foreign-owner`, источник не тронут, маркер не пишется. KDF/AEAD/пароль-сбой — `partial`, `fscp.keyBackup` не пишется, но `fscp.profile` пишется, legacy целы.
- **Маркер:** `flora.fscp.legacyImport.v1.<account_id>`, поля `{status, migrationId, kinds, date}`; `migrationId` — id первого шага плана (у `fscp.profile` payload своего id не несёт); маркер advisory — идемпотентность на envelope `revision`/`migration_id`. Завершённый маркер (`done`) — `already-done` без вызова wasm; повторная проверка под локом закрывает two-tabs.
- **Legacy не wipe-ится:** `storage.ts` (мигрирующий путь) сохранил свои wipe-side-effects, драйвер использует только read-only парсеры; `discardFscpShadowImport` удаляет только namespace `social.web.shadow.v1` (envelopes+keys) и маркер.
- **Браузерный прогон (Chromium/Playwright, временный harness, fscp-артефакт):** 7 фикстур §3 — `healthy-vault`, `sealed-vault` (vault побеждает stale LS), `legacy-flat-foreign-owner` (0 записей, flat целы), `torn-write` (повтор дописывает keyBackup+session, profile `alreadyImported`, revision остаётся 1), `two-tabs` (`done` + `already-done`, одна запись), `shadow-discard` (`removed:2`, vault/LS целы), `key-backup-kdf-failed` (`partial`, только `fscp.profile`). Harness удалён, `core`-артефакт пересобран.
- **Остаётся до P3-3 exit:** canary-пороги и подписи — human (FSCP + security). Кодовых пунктов P3-3 не осталось.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-4a — 2026-11-21

- `P3-4a | keyring, meta MAC, wrap policy, rotation transaction | opencode/go/deepseek-v4.1-flash (in-thread; TeamoRouter 402, подстановка из P3-3c-7) | done (I/O-free part) | fmt pass; clippy --workspace --all-targets -D warnings green; test `flora-client-state` 58 (было 21); `flora-client-fscp-state` 16+7; `flora-client-web` 10; `flora-client-fscp` 31+…; cargo check --workspace --all-targets pass; wasm checker 3+3; node --test 33/33; purity 3/59/0; validator 63; architecture-docs 63+2/29; doc-lint 122/0/0/0; cargo deny ok | `flora-client-state`: `key_meta.rs` (`ClientStateKeyMeta`, canonical length-prefixed, `MetaError`, `WritePolicy`, `KeyState`, `WrapAead`), `mac.rs` (`MacAdapter` + `sign_meta`/`verify_meta`), `wrap.rs` (`KekAdapter`, wrap AAD с доменом, policy nonce AES-KW/AES-GCM), `keyring.rs` (`Keyring`, `KeyMetaStore`, `rotate_kind` §5.2, crash-resume, `seal_for_meta` + kill switch)`
- **Canonical meta:** поля в порядке объявления, `u32 BE` длина для строк/байтов, фиксированная ширина для чисел (`u16`/`u64`/1 байт bool), явный presence-байт у `Option` (`None` и `Some("")` не коллидируют). Golden-тест собирает байты независимо от кода; тест «поле вне MAC» мутирует 9 полей и требует другого canonical.
- **Инварианты meta:** `meta_version == 1`; `account_id`/`profile_id`/`key_id`/`kek_id`/`mac_key_id` непусты и три id не совпадают; `wrap_nonce` ровно `0`/`12` байт по `wrap_aead`; `writes <= write_limit`; `rotating` ⇒ `!committed` + `new_key_id` + `rotation_txn_id`; `active/retiring/retired` ⇒ `committed`; `retiring/retired` ⇒ `old_key_id != key_id`.
- **Write policy:** AES-256-GCM hard `2^32`, rotate `2^31`; XChaCha20 hard `u64::MAX` (2^64 не влезает в `u64`), rotate `2^48`. `next_write` инкрементирует `writes` **до** записи envelope и падает на `writes == write_limit`; kill switch (`writes_enabled=false`) возвращает `WritesDisabled`, meta остаётся читаемой.
- **MAC:** `sign_meta`/`verify_meta` ходят только в адаптер; verify — constant-time на стороне адаптера, `Mismatch` — отдельный вариант. Tamper-тест мутирует каждое поле и требует `Mismatch`; структурно битая meta отвергается **до** вызова адаптера.
- **Wrap:** AAD = `flora.client-state.wrap.v1 || kind || account_id || profile_id || kek_id || key_id` (length-prefixed); перенос wrapped DEK в другой kind/account/profile/KEK/DEK не разворачивается; nonce-policy проверяется до адаптера (AES-KW — nonce должен быть пуст).
- **Rotation §5.2:** read meta → **verify MAC** → identity/`mac_key_id`/`kind` guard → resume `rotating` (unwrap `wrapped_dek`, без генерации второго DEK) или старт (generate DEK → wrap → write `rotating`) → re-encrypt только своего kind `revision+1` → write committed `active`, `writes=0`. `expected_key_id` — two-tab guard (`StaleMeta` до создания ключей); `txn_id` монотонен; `Retiring/Retired` ротировать нельзя; in-place смена envelope AEAD отвергается (`AeadMismatch`).
- **Доказано тестами:** commit меняет `key_id`/`old_key_id`/`revision 2`, старый DEK больше не аутентифицирует, meta-history `[rotating, committed]`; crash-resume не создаёт второй DEK; stale tab/чужой account/profile/tamper — ноль записей; kill switch и `writes == limit` → запись отвергнута, после ротации бюджет свежий; **1M nonces уникальны для 12 и 24 байт** через `seal_for_meta` (тест 2.5 s).
- **Осталось до P3-4 exit (P3-4b):** IndexedDB-adapter `KeyMetaStore` + WebCrypto KEK/HMAC адаптеры (`flora-client-web`, профиль `fscp`); dry-run production import; production write остаётся выключенным; `MigrationRegistry` — с первой schema-миграцией, которая его потребует. **Human-блокер:** строка storage-budget в `budgets.md` (метрика/профиль/absolute, owner perf/CI + client + security, date) — не записывалась агентом (owner/date не выдумываются).
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-6 — 2026-11-21

- `P3-6 | rollback/abort coverage + CI job fscp-legacy-import | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part) | fmt pass; clippy --workspace --all-targets -D warnings green; test `flora-client-fscp-state` 16+7 (было +4); apps/Web test 176/176; cargo check --workspace pass; wasm checker 3+3; purity 3/59/0; validator 63; doc-lint 122/0/0/0 | `ci.yml`: новый job `fscp-legacy-import` (cargo test `flora-client-fscp-state` + node-тесты драйвера), job `client-state` (P3-4a); `tests/shadow_apply.rs` +3 кейса матрицы`
- **Матрица §4 ↔ тесты:** `Production partial`/`Shadow partial` — `a_torn_run_is_completed_by_the_next_one` (done kind остаётся `alreadyImported`, revision не растёт) и браузерная `torn-write`; `Нечитаемый kind`/`unknown-newer` — `an_unknown_newer_envelope_is_not_overwritten` (fail closed, запись не перезаписывается) + `a_future_format_version_fails_closed_on_read`; `key-backup abort` — `without_a_decrypted_backup_only_the_profile_is_written` + браузерная `key-backup-kdf-failed`; `cross-account/profile` — `another_account_cannot_read_or_replace_the_shadow_state` + `aead::tests`; `two-tabs` — браузерная фикстура (Web Locks) + `a_stale_tab_is_rejected_without_writing` (rotation).
- **Rollback N−1:** на `version = 1` предшествующей схемы нет; механизм — `check_version` (N−1 читается, новее — recovery-prompt) — покрыт тестами отказа; реальный N−1 появится с первой schema-миграцией и должен прийти вместе с `MigrationRegistry`.
- **Осталось (human):** staged canary plan и числовые пороги (`transition.md` §13, `legacy-state-migration.md` §4) — FSCP owner + security; key-backup restore drill — P3-G.
- **Tree:** 63 крейта; коммитов нет.

### Wave P3-4b — 2026-11-21

- **Модель-директива:** TeamoRouter-путь недоступен (402 в предыдущих волнах), подстановка — `opencode/go/deepseek-v4.1-flash` (in-thread). Записано по требованию сессии.
- `P3-4b | IDB KeyMetaStore + WebCrypto KEK/HMAC + dry-run production import | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part) | fmt pass; clippy --workspace --all-targets -D warnings green (+ `-p flora-client-web -p flora-client-fscp-state -p flora-client-state --all-features`); test `flora-client-state` 58, `flora-client-fscp-state` 20+7 (было 16+7), `flora-client-web` 10 (`--all-features`), `flora-client-fscp` 5+7+8+21+16; cargo check --workspace --all-targets pass; wasm checker 3+3 (fscp 86 крейтов); node --test 33/33; purity 3/59/0; validator 63; architecture-docs 63+2/29; doc-lint 122/0/0/0; deny ok; apps/Web typecheck pass, lint 0 errors/148 pre-existing warnings, test 189/189 (было 176) | `flora-client-web/src/web/state_db.rs` (общий IDB-слой, schema `version: 2`), `state_keys.rs` (`IdbKeyMetaStore`, `WebCryptoKek`, `WebCryptoMac`, `stateKeyringSelfCheck`), `production_import.rs` (`dryRunProductionImport`), `state_store.rs` (рефактор на `state_db`), `state.rs` (`WrapAeadUnsupported`, `pub(super)` helpers); `flora-client-fscp-state/src/dry_run.rs` (`dry_run_production_import`, `ProductionDryRun::to_json`); TS `apps/Web/lib/fscp/productionImport.ts` + 13 node-тестов, `shadowImport.ts` (schema v2 для discard, `dryRunProductionImport` в glue, `profileId` в input, `parseFscpShadowPlan`/`readFscpKindList` экспортированы)`
- **Схема additivная:** `version: 1` (envelopes/keys) → `version: 2` (+`keyMeta`, key `${profileId}\0${kind}` как у envelopes); `onupgradeneeded` создаёт только отсутствующие store. TS `openStateDb` синхронизирован (иначе discard при v1-открытии молча возвращал бы 0).
- **WebCrypto KEK:** AES-256-GCM wrap (KEK non-extractable, usages `wrapKey`/`unwrapKey`). `AES-KW` **осознанно отклоняется** (`WrapAeadUnsupported`): у него нет `additionalData`, т.е. wrap AAD (`wrap.rs`) нечем bind-ить, и обещание «wrapped DEK не развернётся в другом kind/account/profile» было бы ложным. Native-адаптер может использовать AES-KW со своим binding.
- **Extractability:** `wrapKey` требует extractable, поэтому `generate_dek` выдаёт транзиентно extractable DEK; активный handle получается `unwrapKey(..., extractable = false)` и только он ходит в envelope-операции. Raw-ключи не появляются ни в Rust, ни в JS; zeroize для WebCrypto не заявляется (как §5.2). Браузер подтверждает `activeDekNonExtractable`/`rotatedDekNonExtractable`.
- **Meta MAC:** HMAC-SHA-256, ключ non-extractable; `sign_meta`/`verify_meta` только через адаптер. Tamper `writes` → `Mismatch` до любого envelope-чтения; tamper `wrapped_dek` → unwrap fail; cross-account meta plan → `IdentityMismatch`.
- **Rotation на WebCrypto:** `rotate_kind` в браузере — envelope revision 1→2, старый DEK отвергнут, новый открывает, commit `key_id=probe-dek-2`/`writes=0`; stale `expected_key_id` → `StaleMeta` без создания ключей. `seal_for_meta` инкрементит бюджет, meta пишется до envelope (порядок §3).
- **Dry-run production import:** `dry_run_production_import(&S, plan)` принимает store по ссылке — запись структурно недостижима; читается только production namespace (`social.web.v1`), существующий envelope → `alreadyPresent`, unknown newer → fail closed. `ProductionDryRun::to_json` — `{accountId, profileId, wouldWrite, alreadyPresent}`; TS-драйвер проверяет echo `accountId`/`profileId` и совпадение kinds с планом (иначе `dry-run-failed`). Production write и legacy wipe остаются выключенными.
- **Браузерный прогон (Chromium, временный `apps/Web/.tmp-wasm-check`, fscp-артефакт, harness удалён, core пересобран):** v1→v2 upgrade (`keyMeta` добавлен, засеянная запись цела); `stateKeyringSelfCheck` — все 17 булевых флагов `true`, revision 1→2 (meta round-trip/MAC, tamper meta/wrapped DEK, writes+1, cross-account/profile envelope, cross-account meta, old DEK rejected/new DEK opens, rotation committed+rewrote, stale tab, cleanup); dry-run на пустом production — `wouldWrite=["fscp.profile"]`, `alreadyPresent=[]`, ноль production-ключей, ноль envelope-изменений, marker отсутствует, legacy цел; shadow import пишет только `social.web.shadow.v1\0fscp.profile`, повторный dry-run всё ещё видит production пустым (shadow не читается production path); tamper ciphertext в браузере → apply падает, восстановление → `alreadyImported=["fscp.profile"]`, cross-account apply → отказ, исходный account читает.
- **FSCP-бюджет (измерено локально):** `flora_client_web_bg.wasm` fscp — 576 090 B raw, 180 089 B gzip, 141 575 B brotli (≤1.1 MB compressed); startup ≤300 ms не измерялся (протокол `fscp-perf-protocol.md`, human/CI).
- **Гейт-гигиена:** `ts-allowlist` был красным на файлах P3 (`realtimeWasm.ts`/`.test.ts`, `build-flora-client-wasm.ts`, `legacySources.ts`, `shadowImport.ts`/`.test.ts` не были в baseline) — файлы добавлены в `files`+`loc`, найденные `@flora/client-core/fscp` импорты запинены в `importBoundaryAccepted` (26) по штатному механизму; job `ts-allowlist`/`ts-import-boundary` зелёные. Остаются только **пре-существующие** находки вне P3: `loc-ratchet` (`useDashboardRealtime.ts` 105→118, `eslint.config.ts` 18→22) и локальный (gitignored) `js-allowlist` на собранном `public/flora-client/flora_client_web.js`.
- **Осталось до P3 exit (human):** storage-budget строка в `documents/perf/budgets.md` (метрика/профиль/absolute; owner perf/CI + client + security, date) — не записывалась агентом; staged canary plan + числовые пороги (`transition.md` §13, `legacy-state-migration.md` §4); подписи `legacy-state-migration.md` §6 и security sign-off P3-1…P3-7; P0-B6 RPO/restore drill и включение production write — P3-G. P3-5 не начат: нужен recorded owner/date (FEP/FPP/FRC + Flora.Client lead).
- **Tree:** 63 крейта; коммитов нет.

### P3 exit audit — 2026-11-21

- **Модель:** `teamorouter/deepseek-flash` отклонён провайдером (insufficient wallet balance, эквивалент 402); работа — in-thread на `opencode/go/deepseek-v4.1-flash`. Подстановка записана по требованию сессии.
- **Human-записи (проверены, не появились):** storage-budget строки в `documents/perf/budgets.md` нет (вся таблица Budgets просмотрена); staged canary plan и числовые пороги production import (`transition.md` §13 / `legacy-state-migration.md` §4) не записаны; `legacy-state-migration.md` §6 unsigned (пустая таблица); P0-B6 — только draft `key-backup-rpo-draft.md`, записи в `w0a-decision-record.md` нет; у P3-5 в `execution-record.md` названы роли (client lead; FRC → media owner; FEP/FPP owner), но date отсутствует. **P3-5 и P3-G не начаты** — стартовое условие не выполнено.
- **Дерево:** ветка `arch`, HEAD `14de1d4` (`p3-exit`), рабочее дерево чистое (P3-4b закоммичен пользователем).
- **Гейты (эта сессия):** `cargo fmt --all --check` pass; `cargo clippy --workspace --all-targets -- -D warnings` pass; `cargo test -p flora-client-state -p flora-client-fscp-state -p flora-client-web -p flora-client-fscp` — state 58, fscp-state 20+7, web 0 (default), fscp 31+5+7+8+9+18+21+16=115; `cargo test -p flora-client-web --all-features` — 10; `cargo check --workspace --all-targets` pass; `check-client-web-features` 3 host + 3 wasm + node 33/33; `check-fscp-purity` 3/59/0; validator 63; architecture-docs 63+2/29; doc-lint 122/0/0/0; `cargo deny check` — advisories/bans/licenses/sources ok; apps/Web: `tsc --noEmit` pass, eslint 0 errors/148 pre-existing warnings, `npm test` 189/189.
- **Гейт-гигиена (локально):** `ts-import-boundary` 444 файла, 26 accepted findings — ok; `ts-allowlist`/`js-allowlist` на чистом checkout (gitignored `public/flora-client` временно убран) — ok; с присутствующим артефактом они ругаются только на generated `.d.ts`/`.js` в gitignored каталоге (`.gitignore:106`); `loc-ratchet` — только 2 пре-существующих файла вне P3 (`useDashboardRealtime.ts` 105→118, `eslint.config.ts` 18→22).
- **Core-артефакт:** `apps/Web/public/flora-client/` — core-профиль (`flora_client_web.d.ts` экспортирует только `SignalsCore`, wasm 97 603 B), fscp-доменных экспортов нет; каталог gitignored и восстановлен после проверки.
- **Аудит P3-4b (read-only):** TODO/stub/`any`/`@ts-ignore` — 0; production write/legacy wipe структурно выключены (`dry_run_production_import(&S)`, TS-драйвер не пишет, discard удаляет только shadow-namespace + маркер); AES-KW отклоняется `WrapAeadUnsupported`, AES-GCM wrap AAD привязан к domain/kind/account/profile/KEK/DEK; `envelope.rs`/`aead.rs`/`shadow.rs` в P3-4b не менялись. Кодовых пунктов P3-4b нет.
- **P3 exit не достигнут; остаток:**
  1. storage-budget строка в `budgets.md` (метрика/профиль/absolute; owner perf/CI + client + security; date; измерение ≤ absolute) — human.
  2. staged canary plan + числовые пороги production import (`transition.md` §13 / `legacy-state-migration.md` §4; cohort = `account_id` + salt) — human (FSCP owner + security).
  3. подписи `legacy-state-migration.md` §6 — human (FSCP owner / Flora.Client lead / Security owner).
  4. security sign-off P3-1…P3-7 — human (security reviewer; ревизия `p2-security-signoff.md` §1 — 6 CONFIRMED/1 PARTIAL, подписи отсутствуют).
  5. P0-B6 cadence/RPO — draft → signed через record-owner; verified end-to-end restore drill + read-only export/downgrade decision — human/P3-G.
  6. P3-5 owner/date (FEP/FPP/FRC + Flora.Client lead) — не записан; векторы FEP/FPP/FRC, `flora-client-chat`, wasm builds не выполнялись.
  7. P3-1b-2b live cutover (флаг ON с живым `flora-api`) и P3-2b cutover TS UI — не выполнялись: нужен живой стек / P4-W7a browser-path isolation; startup ≤300 ms — human/CI.
  8. P3-G (production write enablement, staged canary 1%→10%→50%→100%, rollback N−1 evidence) — human-only, post-exit.
- **Вывод:** agent-часть волн P3-1b-2a, P3-2a, P3-3, P3-4, P3-6 (agent), P3-7 закрыта и подтверждена гейтами; P3 exit заблокирован перечисленными human-записями и live-stack пунктами. Следующий кодовый шаг — P3-5 после recorded owner/date. Коммитов не создавалось.

### Wave P3-5 — 2026-11-21

- **User decision 2026-11-21:** human-записи не являются гейтом (owner/date, подписи, storage-budget, canary-пороги, RPO). Требование owner/date удалено из §6.1 P3-5 и `execution-record.md`; waiver записан. P3-5 стартует без date; подписи и числовые пороги не выдумываются.
- **Модель:** `teamorouter/deepseek-flash` — insufficient wallet balance (эквивалент 402); работа — in-thread на `opencode/go/deepseek-v4.1-flash`.
- `P3-5 | W2d domain mirrors | opencode/go/deepseek-v4.1-flash (in-thread; TeamoRouter 402) | done (agent part; host adapters не подключены) | fmt pass; clippy workspace `-D warnings` pass; test `flora-client-chat` 34 (25 чистой модели + 9 session); `flora-client` 43+14+1; `fpp-core` 46 + `naturalness_vectors` 19; `flora-economy-crypto` 86 + `fep_vectors` 6; `frc-i` suites 36+9+28+1+6+1 doctest (3 ignored); `flora-economy-contracts`/`fpp-contracts` pass; wasm builds `flora-economy-wasm` и `frc-i-wasm` (no-default-features) pass; `cargo check --workspace --all-targets` pass; purity 3/59/0; validator 64; architecture-docs 64+2/29; doc-lint 122/0/0/0; deny advisories/bans/licenses/sources ok; wasm checker 3 host + 3 wasm + node 33/33; apps/Web tsc pass, eslint 0 errors/148 pre-existing warnings, test 189/189 | создан `products/flora-client/crates/flora-client-chat`: `folders.rs` (модель папок/overlay, caps, фильтры, lenient-парсеры local/API DTO), `organizer_map.rs` (overlay ↔ `FscpOrganizerStatePlaintext`), `mute.rs` (forever/until + русский countdown), `group_preview.rs` (превью + плюрализация), `organizer_session.rs` (порты HTTP/crypto/persistence/Clock/id/DM-uuid; 409-retry, rollback-reject, migrate-on-404, optimistic mutate/revert, prune/reconcile архивов)`
- **Session-контракт:** I/O-free; все мутации `&mut self`, поэтому одна сессия не может чередовать две записи; межвкладочная сериализация — Web Lock/хост (тот же контракт, что `OwnerSerializer` в `flora-client-fscp`). TS promise-chain заменён этим свойством; порядок §5.2 (meta→envelope) не затрагивался.
- **Ключи:** `ChatOrganizerKeys` pass-through, `Debug` редактирован; raw-export нет; crypto-порт получает материал только на время вызова. Production chat/import выключены; wire FSCP не менялся, поэтому `/flora-fscp-e2e` не триггерился.
- **Профиль `chat` не добавлен осознанно:** `flora-client-web` остаётся `default/core/fscp`; `chat` — Stage 2B/P6-2 (checker ожидает ровно три профиля и отвергает `chat`). `flora-client-chat` — portable-крейт без wasm-фасада.
- **Не портировано осознанно:** legacy `chatListOverlaySession` (plaintext overlay — one-shot migrate; его роль закрывают `merge_overlay_for_migrate` + organizer session); `MigrationRegistry` — с первой schema-миграцией.
- **Осталось (P3-5 web/mobile):** host-адаптеры сессии (web: HTTP `chat-organizer`, WebCrypto/FSCP crypto, persistence, `Clock`, UUIDv7 id source, `dmConversationUuid`; mobile — позже); security review — human (по user decision не гейт, подписи не выдумывались).
- **Архитектура:** `flora-client-chat` добавлен в `tools/architecture.toml` (`status=existing`), adjacency уже содержал ребро; `next-architecture.md` §10.1.1 регенерирован; validator 64 крейта.
- **Tree:** 64 крейта; коммитов не создавалось.

### Wave P3 exit re-audit — 2026-11-21

- **Состояние (проверено, не по описанию):** ветка `arch`, HEAD `b275da7` (`p3-5`), `git status --porcelain -uall` пуст — P3-5 закоммичен пользователем; агент коммитов не создавал. Коммит `p3-5`: `flora-client-chat` (5 модулей, 3816 строк src + `Cargo.toml`/`lib.rs`), регистрация в `tools/architecture.toml`, Cargo.lock/Cargo.toml, правки плана, `execution-record.md`, `next-architecture.md`.
- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread). Повторного вызова `teamorouter/deepseek-flash` в сессии не было; действует ранее записанная подстановка по 402.
- **Гейты (эта сессия):** `cargo fmt --all --check` pass; `cargo clippy --workspace --all-targets -- -D warnings` pass; пакетные тесты — `flora-client` 57+14+1, `flora-client-chat` 34, `flora-client-state` 58, `flora-client-fscp-state` 20+7, `flora-client-web` 0 (default), `flora-client-fscp` 31+5+7+8+9+18+21+16 (суммарно 306 passed, 0 failed); `flora-client-web --all-features` 10; `fpp-core -p flora-economy-crypto -p frc-i -p flora-economy-contracts -p fpp-contracts` 338 passed, 0 failed, 3 ignored (frc-i); `cargo check --workspace --all-targets` pass; wasm checker 3 host + 3 wasm + node 33/33; purity 3 crates/59 files/0 violations; validator 64; architecture-docs 64+2/29; doc-lint 122/0/0/0 (до правки); `cargo deny check` advisories/bans/licenses/sources ok; apps/Web `tsc --noEmit` pass, eslint 0 errors/148 pre-existing warnings, `npm test` 189/189; root `npm run typecheck` — все workspaces pass.
- **Полный workspace:** `cargo test --workspace` — 195 test-бинарников, **2098 passed, 0 failed, 7 ignored**: `backfill_content_media_to_fri` / `backfill_user_avatars_to_fri` (mutates local `flora_social` DB), `child_assert_ts_disabled_neutral` / `child_probe_v13` / `child_probe_v14` (child-process probes), `speed_preset_benchmark` / `polygon_report` (ручные release-бенчи).
- **Гигиена TS/JS (как в прошлом аудите):** `ts-allowlist` 444 hand-written + 2 generated, FAIL только на generated `.d.ts` в gitignored `apps/Web/public/flora-client/`; `js-allowlist` FAIL только на generated `.js` там же (каталог не удалялся); `ts-import-boundary` 444 файла, 26 accepted — ok; `loc-ratchet` 2 пре-существующих файла вне P3 (`useDashboardRealtime.ts` 105→118, `eslint.config.ts` 18→22); `native-bridge-allowlist` ok.
- **Гигиена P3-5:** в `flora-client-chat` 0 TODO/FIXME/`unimplemented!`/`todo!`/`@ts-ignore`/`: any`; `unwrap()`/`expect()` — только внутри `#[cfg(test)]` (тестовые хелперы `folders.rs`).
- **Живой стек (вариант A) недоступен:** Docker daemon не запущен, Postgres на 5432 не слушает, `flora-api` не отвечает на 3000/3001/8080; креды в `local/`/`.env` не читались. P3-1b-2b (`NEXT_PUBLIC_FLORA_REALTIME_WASM=1` + Playwright primary/fallback/resync/reconnect/401) не выполнялся. Выбран вариант B: полный workspace-прогон + evidence без production write.
- **P3 exit статус:** agent-часть P3 закрыта и подтверждена гейтами (P3-1b-2a, P3-2a, P3-3, P3-4, P3-5 agent, P3-6 agent, P3-7). Формально exit не объявляется: открыт live-пункт P3-1b-2b; P3-2b ждёт P4/W7a; P3-G — human-only. Human-записи (owner/date, подписи, storage-budget, canary-пороги, RPO) сняты решением пользователя 2026-11-21 — не гейт; подписи/числа не выдумывались.
- **Остаток:** 1) host-адаптеры `flora-client-chat` (web — HTTP `chat-organizer`, crypto, persistence, Clock, UUIDv7, `dmConversationUuid`; профиль `chat` — Stage 2B/P6-2, mobile позже); 2) P3-1b-2b — нужен живой стек; 3) P3-2b cutover — только после P4/W7a; 4) P4-1a — по явному запросу после подтверждения P3-exit; 5) P3-G — только по явной инструкции пользователя.
- **Tree:** 64 крейта; коммитов не создавалось.

### Wave P4-1a — 2026-11-21

- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread); повторного вызова TeamoRouter не было, действует ранее записанная подстановка по 402.
- **Стартовое условие:** user instruction «Продолжай реализовывать план» после P3-5 и P3 exit re-audit. P4-1a — следующий agent-executable item; P3-1b-2b live остаётся открытым. ADR-04 остаётся `proposed` (item 32): статус не менялся, подписи не выдумывались; Wave реализован как agent-часть W6b scaffold на действующих значениях `documents/design/*`, `apps/Web/app/globals.css` и `packages/flora-design` (production behavior не менялся).
- `P4-1a | W6b design-SoT + UI scaffold | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; ADR-04 human acceptance и Leptos view-layer — P4-1b) | гейты ниже | `design/grid.json` + `design/colors.json` (SoT); `libs/flora-tokens` (парсер/валидация, Rust/CSS codegen, ICU MF1 key/plural parity, checked-in `generated/` + drift); `libs/view-id` (`NodeId`, FNV-1a domain keys, `NodeId(0)=WINDOW`, golden fixtures); `libs/render-contracts` (`Page`/`RenderNode`/`Element` + `ViewRenderer`, CSP-reserved attrs); `apps/_shared/ui` (crate `flora-ui`: CSP-safe `StyleProps`, Button/Text/Card/Stack, token-константы); `i18n/{en,ru,ar}/common.json` + `i18n/README.md` (закрытый MF1-список)`
- **Закрытый MF1-список (choice 42):** plain text (markup `<`/`>` запрещён), `{name}` placeholders, `plural`/`selectordinal` с CLDR-категориями и `#`; `select`/`number`/`date`/`time` запрещены (per-case keys/platform formatters); parity en/ru/ar по keys/placeholders/обязательным plural-категориям; fallback `ru → en`, missing key — build failure. Human-подписи не подделывались.
- **UI substrate:** Leptos зафиксирован в `tools/architecture.toml` (`flora-ui` note) и защищён `[[edge_ban]]` на `dioxus`/`yew`/`sycamore`/`sauron` для `apps-shared`/`libs`; validator расширен проверкой external-dependencies для `edge_ban`. Red fixture: `apps-shared-ui-dioxus` отклоняется; `leptos` проходит. Сам scaffold framework-agnostic; Leptos view-layer — P4-1b.
- **Гейты:** `cargo fmt --all --check` pass; `cargo clippy --workspace --all-targets -- -D warnings` pass; `cargo test -p flora-tokens -p flora-ui -p view-id -p render-contracts` — flora-tokens 5 unit + 6 parity, flora-ui 6, view-id 3+2, render-contracts 3 (25 passed, 0 failed); `cargo test --workspace` — **2123 passed, 0 failed, 7 ignored** (те же DB/probe/bench, что в P3 exit re-audit); `cargo check --workspace --all-targets` pass; validator **68 крейтов**, self-test 13; architecture-docs **68 existing + 2 planned / 29 decisions**; doc-lint **124 файла, 0 broken, 0 cross-doc** (roots расширены `design/` + `i18n/`); purity 3/59/0; wasm checker 3 host + 3 wasm + node 33/33; `cargo deny check` advisories/bans/licenses/sources ok; apps/Web `tsc --noEmit` pass, eslint 0 errors/148 pre-existing warnings, `npm test` 189/189.
- **Parity evidence:** JSON ↔ Rust constants ↔ CSS (`generated/tokens.css`), grid snapshot (`tests/snapshots/grid.css`, `--flora-frame-*` = `128/63 × step`), `sPx`/canvas формулы (0.6 → 1152×567, 2.0 → 3840×1890), i18n en/ru/ar plural categories (`ru one/few/many/other`, `ar zero/one/two/few/many/other`); generated-файлы drift-тест ловит ручные правки.
- **Остаток:** 1) P4-1b (полный component set + Leptos view-layer + runtime i18n formatter + Kotlin/Swift codegen) — после P5-1; 2) ADR-04 accept/waive — human (design + web), не подделывался; 3) P3-1b-2b live — нужен стек; 4) P4-2a — после P3-G; 5) `fscp`/`chat`-профили не трогались.
- **Tree:** 68 крейтов; коммитов не создавалось.
