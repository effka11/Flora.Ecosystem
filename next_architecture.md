# next-architecture — целевая архитектура Flora.Ecosystem

> **Статус: target rev 21.3 — product decision 2026-11-14; review closure 2026-11-14 + execution closure 2026-11-15 (docs-only, product scope/Stage 1/2A/2B/W9 не меняются; closure rev 21.3).** Языковая цель зафиксирована: **Web/Gov — Rust UI (Leptos); Mobile — native UI (Kotlin/Compose + Swift/SwiftUI) + Rust core; Desktop shell — не разрабатывается, зарезервирован (FGCE engine/bindings существуют); core везде Rust.** Hand-written TS/React UI не входит в target; Kotlin/Swift на Mobile — полноценный UI-слой, а не только host glue. WebView/Tauri Mobile UI не используются. Решение записано в [`ADR-22`](documents/adr/adr_22_platform_ui_substrates.md) (`accepted` 2026-11-14); [`ADR-19`](documents/adr/adr_19_rust_mobile_ui.md) — `superseded by ADR-22`; [`ADR-17`](documents/adr/adr_17_desktop_product_start.md) — `deferred/reserved by ADR-22`. **2026-12-12:** end-state web/mobile зафиксирован [`ADR-29`](documents/adr/adr_29_client_end_state.md) (Tier 2 non-chat + mobile auxiliary + visual parity); геометрия клиентского UI — [`ADR-28`](documents/adr/adr_28_client_trellis.md).
>
> **Accepted baseline:** ADR-00/01/05/06/07/08/16/18/20/21 + ADR-22/23/26/28/29. `committed-now` — accepted ADR + product decisions 2026-11-12/2026-11-14: Stage 1 product; Stage 2A full; Stage 2B Rust web UI (ADR-18); Mobile native UI + Rust core (ADR-22); W2d/chat; FCS-2 direction (ADR-21); BFF/cookies (ADR-06/07). ADR-16 rev 20 + ADR-20 — accepted 2026-11-12 (W0a record); их gates сохраняются. **ADR-10/11/14 — accepted 2026-11-22 (content; named sign-off pending).** `proposed` — ADR-03/04/09/12/13/15; они остаются target-входами и требуют acceptance/waiver до зависимой волны (W0a item 30). ADR-10 — waiver не допускается (status-matrix, committed-routes); замена — только superseding ADR с эквивалентной изоляцией. При расхождении с accepted ADR побеждает ADR; proposed ADR не выдаётся за accepted.
>
> **Исполнение.** `committed` не означает «готово к исполнению»: W0b блокирован до закрытия W0a entry checklist (baseline item 11; именные подписи architect/security; ADR-10/04 gates). W0a record: product owner signed 2026-11-12; architect/security named confirmation pending. Rev 21.2 фиксирует UI-субстраты Web/Mobile, статус Desktop shell и уточняет upstream/token/FFI/backup границы; Rev 21.3 — execution + choices closure (replay-store, form token, TS fallback, cache policy, DPoP, service token, i18n SoT, ADR-23 accepted, kill switch); Stage 1/2A/2B scope, сервер, FSCP, contracts и security-модель сохраняются.
>
> **Как читать.** One-page target — [`documents/plan/target_summary.md`](documents/plan/target_summary.md); статусы — [`documents/plan/status_matrix.md`](documents/plan/status_matrix.md); волны/проверки/риски — [`documents/plan/transition.md`](documents/plan/transition.md); Stage 2B — [`documents/plan/stage2b_rust_ui.md`](documents/plan/stage2b_rust_ui.md); Desktop — [`documents/plan/desktop_track.md`](documents/plan/desktop_track.md) (future-only). Числа — только `budgets.md`/`estimates.md`/generated `metrics.md`; в этом документе LOC/import-числа не дублируются. История ревизий — [`documents/plan/next_architecture_changelog.md`](documents/plan/next_architecture_changelog.md).

**Нормативная карта.** Target-нормы — §0.3/§0.4/§0.6–§0.9 + canonical specs + contracts SoT. Canonical specs: web upstream trust — [`web_upstream_trust.md`](documents/security/web_upstream_trust.md); origin bridge — [`origin_bridge.md`](documents/security/origin_bridge.md); CSP/origin matrix — [`csp.md`](documents/security/csp.md); FFI ABI — [`ffi_abi.md`](documents/security/ffi_abi.md); token lifecycle — [`token_lifecycle.md`](documents/security/token_lifecycle.md); client state — [`client_state_envelope.md`](documents/security/client_state_envelope.md); media — [`signed_urls.md`](documents/media/signed_urls.md). §0.5 — сводка carried-forward review closure; §0.3–§0.9 — **сводные таблицы, а не места определения правила**: канонический текст — в указанном ADR/спеке/contracts SoT, при расхождении побеждает источник. История — changelog; статусы — `status-matrix`; волны/DoD — `transition`. **Одно правило — один источник:** decision registry (ID → canonical source) ведётся в `tools/architecture.toml` (W0b) и generated `status-matrix`; CI `doc-lint` сейчас проверяет link integrity; проверка «summary-таблицы не вводят новых правил» и canonical-source ссылок вводится в W0a/W0b (§12). **Committed route list = Tier 1 + Tier 2 non-chat + committed chat (Tier 2 — [`ADR-29`](documents/adr/adr_29_client_end_state.md), 2026-12-12); Tier 3 — вне 0-TS/Next.js-removal DoD.**

---

## 0. TL;DR

**Premise.** Сервер уже Rust и сохраняется. **Stage 1 product** — contracts (`W2a1s` + `W2a1`) + BFF-lite (`W2b1`) + один production-потребитель contracts — `/feed` (SSR list); `/login` — auth/BFF smoke; UI — текущий Next.js/React. **Stage 2A** — Rust-домен клиента (`W1a+W1b+W2c1a` атомарный FSCP code-SoT cutover + `W2a2+W2b2+W2c2` транспорт/auth/session/storage) за переходным Next.js UI; `W2c1b` — aggregate; `W2c1b-security` (non-chat TS removal) — Stage 2B cleanup after fallback window, not gated on `W7b2a2`; `W2c1b-chat` (30-day canary + chat removal) — after `W7b2a2`; `flora-client-web` — wasm-bindgen-библиотека, один client-domain wasm-артефакт на route group; SSR — тонкий TS над generated contracts. **Stage 2B — committed by ADR-18** — Rust web UI: Leptos, Rust DOM/SSR/hydration, `wasm-entry`, `flora-ui`, `flora-client-http`; shell route group — non-chat; messaging origin — отдельный route group `chat`; Next.js upstream — read-only `UpstreamContext` + form-scoped `RenderContext`; TS/React UI удаляется per-route для committed route list; production chat — `W7b2a2`; JS — только glue. **Mobile — committed by ADR-22:** native UI (Kotlin/Compose + Swift/SwiftUI) + native Rust core `flora-client-ffi`; единый bridge contract (`artifacts/contracts/bridge`) + generated Kotlin/Swift/Rust; WebView/Tauri UI отсутствуют; Kotlin/Swift UI — target, не residual. **Desktop — не разрабатывается:** reserved shells `apps/social_desktop`/`apps/gov_desktop` — README-only; Desktop-волны и Desktop-крейты не создаются; архитектурные швы сохранены для будущего ADR.

**Почему так.** Цель — Rust core, Rust web UI и отсутствие hand-written TS/React UI для committed route list, нативный mobile UX. Web получает один Rust-стек с доменом; Mobile — лучший startup/INP/память и нативные a11y/IME; Desktop не тратит ёмкость, пока web/mobile не закрыты.

**Цели Stage 2A.** (1) Rust SoT FSCP (crypto + FSM) с атомарным cutover; (2) Rust транспорт/auth/session/storage; (3) один набор contracts и generated bindings; (4) ноль hand-written domain-логики в TS для покрытых маршрутов; (5) Next.js остаётся переходным presentation-слоем; SSR использует generated contracts и тонкий fetch-адаптер.

**Цели Stage 2B (web).** (1) 0 production hand-written TS в `apps/social_web`/`apps/gov_web` для committed route list; (2) Rust DOM/SSR/hydration; (3) `flora-client-http` для Rust shell; (4) `flora-ui` + `flora-tokens` — design system; (5) JS — только glue (loader/SW/adapters).

**Цели W9 (Mobile).** (1) Native UI на Kotlin/Compose и Swift/SwiftUI для committed route list; (2) Rust core (`flora-client`, `fscp-client`, `flora-client-fscp-state`, `flora-client-chat`) — единственный владелец auth/session/fscp/state/secrets; (3) один FFI/bridge contract, generated Kotlin/Swift/Rust; (4) 0 TS/Expo; (5) нативные a11y/IME/жесты/стор-политика; (6) M1/M2 — quality gates.

**Стадии и гейты.**
- **Stage 1** — contracts (`W2a1`) + BFF-lite (`W2b1`); `__Host-` cookies, CSRF, refresh rotation, CSP baseline; contracts потребляются одним TS-маршрутом. Wasm нет; FSCP остаётся TS и заморожен (только security-фиксы).
- **Stage 2A** — `W1a + W1b + W2c1a` — один атомарный FSCP code-SoT cutover с TS-fallback; `W2a2` — транспорт; `W2b2` — auth/session; `W2c2` — storage/state; `flora-client-fscp-state` — persistence `FscpState`; всё потребляется переходным Next.js UI через `flora-client-web`. `W2c1a` — code SoT + shadow import (`<origin>.shadow.v1`), TS — fallback; production envelope/legacy wipe — `W2c2`. **`W2c1b` — aggregate; `W2c1b-security` (non-chat TS removal) — Stage 2B cleanup after fallback window, not gated on `W7b2a2`; `W2c1b-chat` (30-day canary + chat TS removal) — after `W7b2a2`.**
- **Stage 2B (web, committed)** — `W7a1–W7a3` + `W7b1-ssr` (G1) + `W7b1-hydrated` (G2) + `W7b2a1/W7b2a2/W7b2b–W8`; Leptos primary; G1/G2 — quality gates; провал — capped remediation, не возврат TS UI; Next.js/React удаляется per-route до `W7c`/`W8`.
- **W2d (committed)** — доменные зеркала (chat/economy/personhood/frc-i); **production web chat surface + messaging origin — `W7b2a2`; W2d не выпускает E2E chat в production**; mobile chat — native UI в `W9c2`.
- **W9 (Mobile, committed by ADR-22)** — `W9a` core/FFI + bridge + native shell skeleton → `W9b` native modules → `W9c1` native auth/tabs (M1) → `W9c2` native messages → `W9c3` native feed/profile/settings (M2) → `W9d` cutover/Expo removal → `W9e` TS removal.
- **Desktop** — **не разрабатывается.** `W3/W4/W5a/W5b/W6` не входят в план; reserved shells — `apps/social_desktop`/`apps/gov_desktop`; код и Desktop-крейты не создаются. Запуск — только новым ADR после `W7c`/`W9e`, с named-сценарием, ёмкостью и отдельными оценками.

**Инварианты.** §1 (`INV-01…35`). Кратко: один владелец/писатель DTO; бюджет — CI-гейт; паритет до улучшений; статус — часть контракта; числа — только в источниках; runtime-модель явная; DOM — default, canvas — Desktop-future; один browser auth edge; один BFF-контракт; FSCP state — чистая FSM с `now`/`rng`; persistence — `flora-client-fscp-state`; contracts — в contracts-layer; media — signed URL как bearer-capability; key rotation — state machine; envelope AEAD/nonce фиксированы; крипто-suite FCS-2 — гибридный и без downgrade; UI-субстрат — per platform; Rust UI — committed на web; Mobile — native UI + Rust core; token lifecycle — один владелец на платформу; Next.js upstream — read-only; FFI critical events — без drop + snapshot/resync; backup — RPO/restore drill; JS/TS — glue; Desktop — reserved.

**Что останется не-Rust.** JS-загрузчик wasm, Service Worker, браузерные адаптеры; generated wasm-bindgen bindings; **Kotlin/Swift UI на Mobile** (target, не residual); Kotlin/Swift host glue для платформенных API; tooling. «Уйти от JavaScript» на вебе невозможно; hand-written TS/React UI уходит.

### 0.1. Статус, committed и target

| Понятие | Значение |
| --- | --- |
| `current` | Решение закреплено accepted ADR или ratified W0a record. Только оно может называться `current`. |
| `committed-now` | Продуктовое обязательство: accepted ADR (ADR-16/18/20/21/22) или product decisions 2026-11-12/2026-11-14. Не означает готовность к исполнению: W0a/W0b gates сохраняются. |
| `target` | Целевая карта rev 21.3: Web — Leptos; Mobile — native; Desktop shell — reserved; core — Rust. |
| `conditional` | Ветка не входит в план до named продукта/триггера: Tier 3; Desktop — reserved/not developed (future ADR). |
| `proposed` | ADR существует, но не принят; committed scope не даёт; может быть blocking prerequisite/гейтом зависимой волны. |

Правила: (1) current и target не смешиваются в одной ячейке; (2) `committed` без accepted ADR или записанного product decision — блокер W0a; (3) при расхождении документа и accepted ADR побеждает ADR; (4) статусная матрица — единственный источник статусов; (5) **W0b не стартует, пока W0a entry checklist не закрыт**; (6) **смена UI-субстрата Web/Mobile или запуск Desktop — только superseding ADR**; (7) **Mobile native — committed; WebView/Tauri Mobile UI не являются target и требуют superseding ADR**.

**Граница цели.** Web/Gov — Rust UI для committed route list, включая chat (`W7b2a2`). Mobile — native UI для committed route list, включая chat (`W9c2`). Desktop — вне цели: только архитектурные швы и future-reference документы. Молчаливое исключение chat запрещено; residual TS/React для committed route list не допускается.

**Goal split (rev 21.2).** (1) **Committed:** Stage 1 product; Stage 2A full Rust-домен; Stage 2B Rust web UI (ADR-18); Mobile native UI + Rust core (ADR-22); W2d/chat; FCS-2 direction (ADR-21). (2) **W0a gates (ADR-20):** acceptance conditions, budgets, framework spike, Tier 1 sign-off — исполнение, не scope. (3) **Нет fallback-ветки по scope:** отказ от Stage 2A/W2d/Rust web UI/Mobile native — только superseding ADR. (4) **Desktop:** не разрабатывается; future ADR after W7c/W9e.

### 0.2. Правила выбора

1. **UI-субстрат — per platform.** Web/Gov — Rust DOM (Leptos primary; Dioxus — contingency after spike, ADR-20 §10); Mobile — native Kotlin/Compose + Swift/SwiftUI; Desktop — reserved, не разрабатывается. Доменная логика — Rust на всех.
2. **TS/React UI уходит.** В `apps/social_web`/`apps/gov_web` нет hand-written TS/React UI для committed route list; в `apps/mobile` (target; current `apps/mobile`) нет TS/Expo после `W9d`. TS остаётся только в generated bindings, JS-загрузчике, SW, браузерных адаптерах, тестах и tooling.
3. **Kotlin/Swift UI — target Mobile.** Hand-written Kotlin/Swift UI-экраны разрешены и являются нормой; Kotlin/Swift host glue — только платформенные API, lifecycle, permissions, camera, push, audio, files, secure storage, background, packaging.
4. **Core — Rust везде.** Auth/session/fscp/state/secrets/transport — в `flora-client`, `fscp-client`, `flora-client-fscp-state`, `flora-client-chat`, `flora-client-native`, `flora-client-ffi`. UI не получает токены, ключи и raw state.
5. **Один browser auth edge.** Stage 1/2A — Next.js BFF-lite (transitional); Stage 2B — Rust shell. Production dual-run auth запрещён.
6. **Один client-domain wasm-артефакт на route group (web).** Stage 2A — `core`/`fscp`; Stage 2B — shell (non-chat) и messaging (`chat`) — отдельные `wasm-entry` route groups (UI + domain). Mobile UI wasm не использует.
7. **SSR — Rust shell в Stage 2B.** Stage 2A SSR — generated TS + thin fetch; Stage 2B — Rust SSR/hydration; `flora-client-http` — Rust shell.
8. **Mobile UI↔core — один bridge contract.** FFI — единственный транспорт; `artifacts/contracts/bridge` — SoT; generated Kotlin/Swift/Rust; второй UI↔core contract запрещён.
9. **Статус — часть контракта.** Proposed scope не выдаётся за current; committed-now не дефандируется без superseding ADR.
10. **Desktop — только по ADR.** Никакие Desktop-крейты, `apps/social_desktop`/`apps/gov_desktop` (reserved README-only) или волны не создаются до отдельного ADR; `desktop_track.md` — future reference.

### 0.3. Pre-execution closure (ADR-20 + rev 21.2 errata)

[`ADR-20`](documents/adr/adr_20_pre_execution_closure.md) (`accepted` 2026-11-12, W0a) закрывает разрывы, блокирующие исполнение; rev 21.2 заменяет Mobile IPC/UI-substrate нормы и уточняет upstream/token/FFI/backup.

| Решение | Норма |
| --- | --- |
| Artifact | Web: один wasm-артефакт на route group; страница грузит один; production entry exports only facade; domain exports feature-gated. Stage 2B: shell route group — non-chat; messaging origin — отдельный route group (`chat` profile) с собственным `wasm-entry`/бюджетом. Mobile: wasm UI отсутствует. |
| Mobile IPC (rev 21.2) | Один host-neutral UI bridge contract (`artifacts/contracts/bridge`); FFI — единственный транспорт; generated Kotlin/Swift/Rust; `flora-client-ffi` — UI path; background — `bridge-background` schema under same FFI transport; `flora-client-bridge-contracts` — DTO; `bridge_abi_version`/`ui_build_id` handshake; bounded queue/backpressure/cancel; critical kinds не теряются (durable state; coalesce into snapshot); `state.snapshot`/resync; UI не видит секреты. |
| Upstream trust | Next.js upstream — read-only `UpstreamContext`; мутации только shell; `RenderContext` carries a standalone form-scoped single-use token; session CSRF не покидает shell; inbound `X-Flora-*`/`Authorization`/cookies strip; HTML — allowlist-rewriter + fuzz. |
| Token lifecycle | Web-токены — только `__Host-` cookies; refresh — shell/BFF; `flora-client` web token-free; native core владеет токенами через OS secure store; `TokenStore`/`SessionTransport`; один refresh owner на платформу. |
| FFI delivery | Critical event kinds не теряются: durable state + bounded backpressure; event may coalesce into `state.snapshot`; droppable — счётчики; `state.snapshot`/resync; `generation` в envelope/snapshot. |
| Migration | `W2c1a` shadow-импортирует `fscp.profile`/`fscp.session`/`fscp.keyBackup` в `<origin>.shadow.v1` и включает минимальный `StateStore`; production import/write — `W2c2` после keyring/meta MAC + `FscpEpochCheck`; mapping/fixtures — `documents/security/legacy_state_migration.md`; нечитаемый `kind` — re-unlock + key-backup restore; молчаливый reset запрещён. |
| Backup/RPO | W0a фиксирует key-backup cadence/RPO; last-backup UX; restore drill со stale/offline backup; production envelope write gate включает RPO. |
| Browser parity | Per-browser CSP/TT/COEP status (`enforced`/`fallback`/`residual`); WebKit/Firefox tests; budget/residual — `csp.md`. |
| Service identity | Internal routes shell → `flora-api` — short-lived service JWT (EdDSA, KMS `kid` ring, `aud=flora-api-internal`, TTL ≤5 min, refresh at 50%, overlap ≥ TTL + 60 s); rotation/revocation/overlap; probe non-shell → 403/404; network allow-list — второй слой; mTLS — escalation при service mesh/SPIFFE. |
| Gates | G1/G2 — web SSR/hydration + a11y/IME/SEO; M1/M2 — native device a11y/IME/performance/store; perf — отдельно в `budgets.md`; W7b2a2/W9c2 не стартуют без гейта. |
| W2d closure | W2d committed; production web chat surface — `W7b2a2`; mobile chat — native UI `W9c2`; `W2c1b-security` closes after fallback window; `W2c1b-chat` closes after `W7b2a2` canary; no permanent dual-stack. |
| Mobile security (rev 21.2) | OS keystore/secure enclave; app sandbox; no WebView for user content; deep link/intent validation; markdown allowlist-sanitizer; FFI payload validation; no secrets in UI; wipe on logout/account switch; screenshot protection — по продукту. |
| No-JS | Gov/public рендерят и отправляют формы без wasm; wasm — enhancement. |
| SSR data | Authenticated routes — buffered SSR + snapshot после данных; public/SEO — streaming opt-in без snapshot. |
| Remediation | ≤2 цикла на гейт, затем продуктовое решение; открытый «remediation only» запрещён. |
| Execution | AI-implemented; speed not priority; W0a фиксирует agent waves/review/verification; оценки — scoping, не календарь. |
| Complexity | 1 auth edge per app origin; 1 target web UI-субстрат (в переходе Stage 2B — Next.js upstream + Leptos); 1 Mobile UI↔core bridge contract + 1 background ABI schema; 1 web wasm-артефакт на route group; 1 token owner per platform; 1 read-only upstream context; 1 messaging artifact; новый крейт/ABI — с consumer и retirement plan; новые Desktop-крейты/волны не создаются; FGCE engine/bindings — существующий. |

### 0.4. Spec closure for planning

| Тема | Решение | Детали |
| --- | --- | --- |
| Status model | `committed-now` — accepted ADR + product decisions 2026-11-12/14. ADR-22 accepted; ADR-19 superseded; ADR-17 deferred. W0b блокирован до W0a record. | §0.1; `status-matrix` |
| Route group | Web deployment entry, обслуживаемый одним `wasm-entry`; Stage 2A — route family (feed/messages), Stage 2B — shell route group (non-chat) + messaging route group (`chat`) на приложение; Tier 1 feature set фиксируется в W0a; новый deployment entry — только ADR. Mobile route group — native app module, wasm нет. | §1.1, §7; ADR-20 §2 |
| Auth edge | Production: `flora-api` не доступен из браузера; web shell — единственная browser auth edge **на каждом app origin** (Social/Gov/messaging — separate origins/trust boundaries; messaging — bridge token only, not a second auth edge). Next.js upstream — read-only `UpstreamContext`; мутации только shell; `RenderContext` carries a standalone form-scoped single-use token. Native mobile/Desktop — публичный DPoP-bound Bearer endpoint (ES256 per-device key) с rate-limit/abuse controls; app attestation — optional issuance-time check; plain Bearer rejected; W0a gate before W9c1 production; W9c1 non-production until closed; W9c2 blocked until closed; internal routes на native listener отсутствуют. | §9, §9.2; `web_upstream_trust.md` |
| No-JS forms | SSR-формы Gov/public работают без wasm: `POST` → server validation → `303`/re-render; CSRF — hidden field; wasm — enhancement. | §9.2 |
| CSP styles | Rust UI emits classes; dynamic values only via `flora-ui::style_props`; `style-src-attr 'none'`; inline `style` attributes запрещены; per-browser status — [`csp.md`](documents/security/csp.md). | §9.2.1; `csp.md` |
| State rollback | `revision` защищает от stale write; native — trusted monotonic anchor (OS keystore/secure store); mobile native — OS counter; web — residual risk документирован; FSCP restore требует server epoch/sequence validation. | §8.3; `client_state_envelope.md` §6 |
| FFI chat | `flora-client-ffi` собирается без `chat` для W9a; `chat` — feature, включается в W9c2. ABI additive; bridge schema versioned; critical kinds не теряются (durable state; coalesce into snapshot); `state.snapshot`/resync. | §8.1; W9a/W9c2; `ffi_abi.md` |
| FCS-2 | **FCS-2 — `P-FCS2` (ADR-21 + ADR-26).** FCS-1 retired: v1 write/read удаляются атомарно на `FCS2-G2`; v1-история/backup/media не читаются. MLS/key transparency — v2.1. | §8.4; ADR-21; ADR-26; `fscp_v2.md` |
| Media signing | Ed25519 + `kid` ring primary; owner — media-owning module (`flora-content` general media, `flora-messaging` chat attachments); shared `media-signing-contracts` создаётся в `W2a1s`; `flora-api` — route only; native `POST /media/sign` для mobile/Desktop; media origin cookie-free. | `signed_urls.md`; pre-execution §5 |
| SSE broker | Production >1 shell instance requires Redis pub/sub; reconnect replay — Redis-backed window или explicit `resync` budget; single instance — только dev/single-node с записанным риском. | §9.2 |
| Mobile bridge | SoT — `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift; Rust-крейт `flora-client-bridge-contracts`; FFI command/event ABI — owner `flora-client-ffi`; hand-written DTO запрещены; critical kinds not lost; event may coalesce into `state.snapshot`; resync. | §5, §8.1; `ffi_abi.md` |
| Canonical sources | Statuses — `status-matrix`; route list — `committed-routes`; waves/DoD — `transition`; budgets — `budgets`; estimates — `estimates`; Stage 2B — `stage2b-rust-ui`; Desktop future — `desktop-track`; state — `client-state-envelope`; media — `signed-urls`; upstream — `web-upstream-trust`; bridge — `origin-bridge`; CSP — `csp`; FFI — `ffi-abi`; tokens — `token-lifecycle`. | §15 |
| Token lifecycle | Web — `__Host-` cookies + shell refresh; `flora-client` web token-free; native core — OS secure store; `TokenStore`/`SessionTransport`; один refresh owner на платформу. | `token_lifecycle.md`; W2b1/W2b2/W9a |
| Backup/RPO | W0a фиксирует key-backup cadence/RPO; last-backup UX; restore drill со stale/offline backup; production envelope write gate включает RPO. | `client_state_envelope.md` §6; W2c2 |
| Browser parity | Per-browser CSP/TT/COEP status; fallback/residual; WebKit/Firefox tests. | `csp.md`; G1/G2 |
| Service identity | Internal routes — short-lived service JWT (EdDSA, KMS `kid` ring, `aud=flora-api-internal`, TTL ≤5 min); rotation/revocation/overlap; probe non-shell → 403/404. | `transition.md`; W7a |

### 0.5. Carried-forward review closure (rev 20.1–20.6)

Эти решения остаются нормативными; меняются только Mobile UI substrate и Desktop status.

| Тема | Решение |
| --- | --- |
| End-state web | **Rev 20.1 (historical):** W7c removes Next.js for committed route list (Tier 1 + committed chat, including `/messages`); Tier 2 non-chat/Tier 3 — out of DoD. **Errata 2026-12-12 ([ADR-29](documents/adr/adr_29_client_end_state.md)):** Tier 2 non-chat входит в 0-TS DoD; Tier 3 — out of DoD; Gov — separate committed W8; `products/fscp/ts` removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` removed at W9e. |
| Auth edge cutover | Stage 1/2A: Next.js front-door **per app origin**. Stage 2B с W7a1: Rust shell front-door **per app origin**; Next.js — upstream renderer для немигрированных маршрутов. Shell снимает browser cookies, подписывает **read-only** `UpstreamContext` (`aud=web-upstream`, TTL ≤ 30 s, user/session/roles + route scope, без токенов) и проксирует только `GET`/`HEAD`/`OPTIONS` data calls Next.js через `/_internal/upstream/*`; callback hop selected; прямой `Next.js → flora-api` запрещён. Render path — signed `RenderContext` (`form_token` single-use + route scope + `request_id`, `RenderContext` TTL ≤ 60 s; `form_token` TTL — 30/60 min per `web_upstream_trust.md`); session CSRF не передаётся. Shell strip-ит inbound `X-Flora-*`/`Authorization`/cookies; upstream HTML — allowlist-rewriter. |
| DEK/keyring | DEK — один на `kind`; keyring хранит `ClientStateKeyMeta` per kind; KEK общий; `writes`/limit/state/rotation — per kind; ротация KEK переупаковывает все DEK (web — transient extractable unwrap в dedicated Worker, Worker завершается после rewrap; «zeroize» для WebCrypto не заявляется; residual risk в `client_state_envelope.md` §5.2); `ClientStateKeyMeta` MAC включает `account_id`/`profile_id`; cross-account meta swap — fail closed. |
| CSRF vs context | Session CSRF — стабильный session-bound double-submit (`__Host-flora_csrf`); ротируется при login/session establishment, не при access refresh; anonymous token не переиспользуется после login. `UpstreamContext.csrf_token` отсутствует; `RenderContext` carries/references a standalone form-scoped single-use token, не session CSRF. |
| Upstream keyring | `UpstreamContext` подписывается KMS-backed key ring; `kid` в контексте; active/retiring; overlap ≥ TTL + 60 s; Next.js reads public ring from shell `/_internal/keys/upstream` (loopback/mTLS) или KMS; cache ≤ 60 s; unknown `kid` → refetch; revoked `kid` → reject. |
| Native edge | Browser-facing `flora-api` — Bearer-only после W7a, isolated, no cookie/CORS; до W7a cookie-fallback — только shell-facing + isolation. Native mobile/Desktop — public DPoP-bound Bearer endpoint (ES256 per-device key), rate-limit/abuse controls, app attestation optional (W0a gate before W9c1 production; W9c1 — non-production until closed; W9c2 blocked until closed); internal routes (media byte, bridge control-plane) только на shell-facing listener; native public — `POST /media/sign` + `POST /fscp/epoch-check`; deployment probe. |
| FSCP epoch | `FscpEpochCheck` server DTO — `flora-messaging-contracts`; generated copy — `flora-client-api-contracts`; server validation — `fscp-core` over primitives; web route: client → shell `/api/fscp/epoch-check` → `flora-api` internal; native Mobile route: `flora-api` native public `/fscp/epoch-check` (Bearer/rate-limit); server prerequisite — `W2a1s`; client consumes `W2c2`. |
| Bridge schema | SoT — `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift; `flora-client-bridge-contracts`; `flora-client-ffi`/native host — consumers; hand-written DTO запрещены; critical kinds not lost; event may coalesce into `state.snapshot`; resync — [`ffi_abi.md`](documents/security/ffi_abi.md). |
| Hop budget | Callback selected; shell-prefetch not selected; shell→api ≤10 ms p95 co-located; TTFB/LCP includes hop; numbers — `budgets.md`. |
| Gov Tier 1 | W8 start gate: Gov Tier 1 route list — `recorded; signature waived 2026-11-26`; W8 DoD = 0 hand-written production TS в `apps/gov` для recorded list; W8 DoD не расширяется на Tier 3; `/moderation` live data plane входит в W8. |
| FCS-2 scope | FCS-2 — отдельный этап `P-FCS2`; FCS-1 retired by ADR-26; ML-KEM/ML-DSA — FCS-2 core, не feature v1; v1 write/read cut атомарно на `FCS2-G2`. |
| Entry contract | Production `wasm-entry` экспортирует только entry facade (`entry_abi_version`, `start`, `hydrate`, `on_sw_message`, `on_browser_event`); domain API exports — feature-gated. Mobile native не использует web-entry; его entry — native app + FFI. |
| Contract ownership | `bff-contract` — browser behavior/policy; `shell-contract` — control-plane wire + SSE envelope + `UpstreamContext` + `RenderContext` + `/api/fscp/epoch-check` proxy route. Один owner на поле. |
| No-JS auth | Shell делает proactive refresh перед проксированием любого запроса, включая POST; upstream 401 после мутации не replay-ится; CSRF stable per session. |
| CSP/TT | Framework spike обязан доказать `style-src-attr 'none'` на dynamic list/drag/animation и `require-trusted-types-for 'script'` на hydration/user content; inline styles запрещены; иначе spike fail. Per-browser status (`enforced`/`fallback`/`residual`) — [`csp.md`](documents/security/csp.md). |
| UI wasm budget | Route-group cap — `budgets.md`; UI sub-budget — W0a; full-route-group spike — W6b/W7b1; при нехватке — route-list cut или route-group split via ADR; «lazy module split inside one artifact» не является механизмом (один wasm-модуль инстанцируется целиком); новый deployment entry — ADR. |
| Logout | Shell отправляет `bridge:lock`/`bridge:logout` в messaging origin; account switch проверяется по `account_id`/`session_id`; старые keys/plaintext недоступны. Mobile native — тот же wipe на logout/account switch; OS keystore очищается. |
| `flora-api` isolation | Separate hostname/port + no cookie/CORS; ingress allow-list — shell only; native — DPoP-bound Bearer + rate-limit; app attestation optional; W0a gate before W9c1 production; W9c1 non-production until closed; W9c2 blocked until closed; deployment probe; listener/route partition. |
| FSCP restore | Web restore использует server epoch/sequence check; без него — обязательный re-unlock. Mobile native — OS monotonic anchor + server check; re-unlock + key-backup restore при mismatch. Backup cadence/RPO и restore drill со stale/offline backup фиксируются в W0a; production envelope write gate включает RPO. |
| Residual topology | После W7c Rust shell — единственная browser auth edge **на каждом app origin**; Next.js, если остаётся для Tier 3, — read-only upstream renderer за Rust shell, не второй shell; residual требует signed acceptance (security + web + product) и compromised-upstream test; `W9e` не удаляет `@flora/client-core` при supported residual consumer. |
| Token lifecycle | Web-токены — только `__Host-` cookies; refresh — shell/BFF; `flora-client` web token-free; native core — OS secure store; `TokenStore`/`SessionTransport`; один refresh owner на платформу. |
| Media contracts | `media-signing-contracts` создаётся в `W2a1s`; shared DTO; no hand-written mirror; `signed_urls.md` target-normative after ADR-10. |
| Service identity | Internal routes shell → `flora-api` — short-lived service JWT (EdDSA, KMS `kid`, `aud=flora-api-internal`, TTL ≤5 min); rotation/revocation/overlap; probe non-shell → 403/404. |

### 0.6. Product decisions 2026-11-14 (rev 21.2)

| Решение | Норма |
| --- | --- |
| Web UI | **Leptos committed** (ADR-18); Rust DOM/SSR/hydration; `wasm-entry`; `flora-ui`/`flora-tokens`; no hand-written TS/React для committed route list; JS — glue. |
| Mobile UI | **Native committed** (ADR-22): Kotlin/Compose + Swift/SwiftUI; `apps/mobile/android`/`ios` (target; current `apps/mobile`); Rust core `flora-client-ffi`; один bridge contract; no WebView/Tauri UI; no Expo/RN после `W9d`. |
| Mobile core | Core везде Rust; UI не видит токены/ключи/raw state; auth/session/fscp/state/secrets — в `flora-client`/`fscp-client`/`flora-client-fscp-state`/`flora-client-ffi`. |
| Desktop | **Не разрабатывается.** Reserved shells — `apps/social_desktop`/`apps/gov_desktop` (README-only); Desktop-волны и Desktop-крейты не создаются; `desktop_track.md` — future reference; запуск — новым ADR после `W7c`/`W9e`. |
| 0 TS | TS/React UI уходит; Kotlin/Swift UI — target Mobile; TS остаётся только generated bindings/JS glue/tooling; `products/fscp/ts` (target `products/fscp/ts`) removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` at W9e. |
| W9 re-scope | W9a core/FFI + bridge + native shell; W9b native modules; W9c1 auth/tabs (M1); W9c2 messages; W9c3 feed/profile/settings (M2); W9d cutover; W9e TS removal. |
| Estimates | Mobile native ×2 UI — re-baseline в W0a; числа — только `estimates.md`; Stage 1 + 2A — первая ценность. |
| Docs | `next-architecture` rev 21.2 → 21.3; `status-matrix`, `target-summary`, `transition`, `estimates` синхронизируются; ADR-22 — решение. |

### 0.7. Review closure rev 21 (mobile/Desktop substrates, historical)

| Тема | Решение | Гейт / документ |
| --- | --- | --- |
| Mobile FFI | `flora-client-ffi` — UI path и background ABI; один bridge contract; generated Kotlin/Swift/Rust; command/event/cancel/backpressure; `bridge_abi_version`/`ui_build_id`; no secrets. | W9a; `artifacts/contracts/bridge` |
| Mobile security | OS keystore/secure enclave; app sandbox; no WebView for user content; deep link/intent validation; markdown allowlist-sanitizer; FFI payload validation; screenshot protection — по продукту. | W9a/M1; `apps/mobile/agents.md` |
| Mobile a11y/IME | Native Compose/SwiftUI a11y, IME, selection, focus, RTL, zoom; device lab; M1/M2 binary gates. | M1/M2 |
| Mobile performance | Cold start, INP, memory, app size, crash-free; `mobile-ref`; no wasm UI overhead. | `budgets.md` |
| Web Leptos | Framework spike до W7b1; SSR/hydration/a11y/IME/SEO; `style-src-attr 'none'`; G1/G2. | W0a; `stage2b_rust_ui.md` |
| Desktop reserved | `apps/social_desktop`/`apps/gov_desktop` — README-only, no code, no Desktop crates/waves; future ADR after W7c/W9e. | §4; `desktop_track.md` |
| Docs/status | ADR-22 accepted; ADR-19 superseded; ADR-17 deferred; `status-matrix`/`target-summary`/`transition`/`estimates` updated. | §15 |

### 0.8. Review closure rev 21.2 (all axes)

| Тема | Решение | Гейт / документ |
| --- | --- | --- |
| Next.js upstream trust | `UpstreamContext` — read-only; мутации только shell; `RenderContext` carries a standalone form-scoped single-use token; session CSRF не покидает shell; inbound `X-Flora-*`/`Authorization`/cookies strip; HTML — allowlist-rewriter + fuzz. | `W7a1`/`W7a2`; [`web_upstream_trust.md`](documents/security/web_upstream_trust.md) |
| Token lifecycle | Web-токены только в `__Host-` cookies; refresh — shell/Next.js BFF; `flora-client` web token-free; native core владеет токенами через OS secure store; `TokenStore`/`SessionTransport`; один refresh owner на платформу. | `W2b1`/`W2b2`/`W9a`; [`token_lifecycle.md`](documents/security/token_lifecycle.md) |
| KEK rotation | Transient extractable DEK — только в dedicated Worker; Worker завершается после rewrap; «zeroize» для WebCrypto не заявляется; residual risk в threat model; при неприемлемом риске — re-encrypt envelope. | `W2c2`; [`client_state_envelope.md`](documents/security/client_state_envelope.md) §5.2 |
| FFI delivery | Critical kinds not lost: durable state + bounded backpressure; event may coalesce into `state.snapshot`; droppable kinds — счётчики; `state.snapshot`/resync; `generation`. | `W9a`; [`ffi_abi.md`](documents/security/ffi_abi.md) |
| Backup/RPO | W0a фиксирует key-backup cadence/RPO; last-backup UX; restore drill со stale/offline backup; production envelope write gate включает RPO. | `W2c2`/W0a; [`client_state_envelope.md`](documents/security/client_state_envelope.md) §6 |
| Media contracts | `media-signing-contracts` создаётся в `W2a1s`; shared DTO; ручное зеркало запрещено. | `W2a1s`/W0a; [`signed_urls.md`](documents/media/signed_urls.md) |
| Browser parity | Per-browser CSP/TT/COEP status (`enforced`/`fallback`/`residual`); WebKit/Firefox tests; budget/residual. | G1/G2; [`csp.md`](documents/security/csp.md) |
| Service identity | Short-lived service JWT (EdDSA, KMS `kid`, `aud=flora-api-internal`, TTL ≤5 min) с rotation/revocation/overlap; probe non-shell → 403/404. | `W7a`; [`transition.md`](documents/plan/transition.md) |
| Messaging origin artifact | Отдельный route group с собственным `wasm-entry`/`chat` profile и бюджетом; chat keys не живут на shell origin. | `W7b2a2`; [`origin_bridge.md`](documents/security/origin_bridge.md) |
| Web/Gov CI | Явные CI-jobs для `apps/web`/`apps/gov` (typecheck/lint/test/audit); root `npm run ci` их не покрывает. | `W0b`/`W7c`; §12 |
| Doc integrity | Canonical specs выше; link-check/doc-lint реализован (`tools/doc_lint.mjs`, `npm run doc:lint` в `npm run ci`); FGCE/`products/frc/ts`/`apps/*` пути reconciled. | W0a; §12 |

### 0.9. Execution closure rev 21.3 (2026-11-15)

| Тема | Решение | Гейт / документ |
| --- | --- | --- |
| ReplayStore | Shell-owned Redis-backed TTL registry для `bridge_ticket`/`form_token` + form idempotency records: atomic `SET NX PX`, key hash, fail closed; in-memory — dev/single-node only; это не server-side session store. W7a exit включает Redis HA/SLO, multi-instance/restart tests, per-endpoint degradation matrix, runbook. | W7a; `origin_bridge.md`; `web_upstream_trust.md`; `bff-contract`/`shell-contract` |
| Form token | `form_token` TTL 30 min default / 60 min Gov long-form; standalone signed token (`aud=web-form`), TTL independent of `RenderContext`; bound to session/route/form/account/origin; anonymous Gov/public — `session_id=none`/`account_id=none` (route/form/origin/exp); single-use; consumed-token marker TTL = token TTL; expiry re-renders form; hash — `Idempotency-Key`; `RenderContext` remains ≤60 s. | W7a; `web_upstream_trust.md`; §9.2 |
| Form idempotency | Replay within 10 min returns cached result; idempotency record — `submission_id` + status + response digest + redirect target (`Location`, только для 303), без response body, TTL = 10 min replay window; in-flight duplicate — 409 + `Retry-After`; completed duplicate — replay status + `Location` (303), body не воспроизводится; after idempotency window — 403/409; store — ReplayStore, fail closed; clock skew ±60 s. | W7a; `web_upstream_trust.md`; §9.2 |
| TS fallback | Rust-first; new sessions/tabs use Rust; TS fallback only for pre-cutover open tabs; security fix that cannot be backported → `fscp_fallback_disabled` (signed release/config) + forced reload; `W2c1b` split into security (non-chat) and chat phases. | W2c1a/W2c1b; §8.2 |
| W2c1b split | `W2c1b` — aggregate label (ADR-22); `W2c1b-security` — Stage 2B cleanup after fallback window, not gated on `W7b2a2`; `W2c1b-chat` — after `W7b2a2` canary; `products/fscp/ts` removal belongs to security phase; chat TS и `@flora/client-core` FSCP subpath — wasm-backed `flora-client-web` fscp profile until W9d. | W2c1a/W2c1b; FSCP + web |
| Cache policy | `ClientCacheSnapshot` — единственный client-side cache (dehydrated SSR snapshot); persisted projections (`fscp.*`, `chat.cache`) — state через `flora-client-state`, не cache; default — snapshot для authenticated routes; opt-out only by W0a decision with measured TTFB/LCP budget; public/SEO — streaming without snapshot; client-side read-through не вводится; server-side read-through only for public/non-user data with public-only cache key; G2 validates budget. | W0a/G2; §7.1/§9.2 |
| Dioxus errata | ADR-23 (`accepted` 2026-11-15): Leptos primary; Dioxus approved contingency within Rust UI substrate; activation only by recorded ADR-20 §10 framework-spike decision; no superseding ADR; one substrate in production. | W0a/framework spike; ADR-23; `stage2b_rust_ui.md` |
| Upstream kill switch | Per-route `upstream_enabled=false` + global disable; shell serves 503/maintenance for affected residual routes; no Next.js auth edge after W7a production closure / W7c; revoke/rotate upstream keys on incident; rewriter fail closed. | W7a/W7c; §9.2; `web_upstream_trust.md` |
| Wrap nonce | `wrap_aead`/`wrap_nonce` policy: AES-KW without nonce or AES-GCM with CSPRNG nonce, unique per KEK, wrap limit + rotation. | W2c2; `client_state_envelope.md` |
| Web/Gov CI | Explicit CI jobs for `apps/web`/`apps/gov` typecheck/lint/test/audit in W0b; root `npm run ci` does not cover them. | W0b; §12 |

## 1. Принципы

1. **Одна дверь на слой, а не на всё (INV-01).** `Engine::submit` у FGCE — форма для движка; она не масштабируется на текст, ввод и анимацию. Web UI — Leptos; Mobile UI — native.
2. **Лист без Flora-домена (INV-02).** Functional-ядра берут только внешние pure-Rust крейты и contracts; Social/domain-модули не импортируют. Всё, что требует платформы, живёт в хосте/адаптере.
3. **`unsafe` и платформа — только в хосте и адаптерах (INV-03).** FFI/JNI/Swift-границы — в `flora-client-ffi`/native host; бизнес-логика — в Rust core.
4. **Шов — значение или read-only порт (INV-04).** Внутри Rust допустим read-only trait-порт без владения; byte-ABI — только на границе FFI/wasm/C ABI; каждый ABI имеет версию и conformance.
5. **Направление зависимостей — явный DAG (INV-05).** `apps → apps/_shared → {libs, functional engines}`; `apps/social_web → flora-client-web → flora-client → fscp`; `apps/mobile/android|ios → flora-client-ffi → flora-client → fscp`; `libs → libs/ui-contracts`; `apps → products/flora_client → products/fscp`. Запрещены `libs → apps`, `libs → Flora.Social`, `functional → Flora.Social`, `Flora.Client → apps`, Mobile UI → FSCP напрямую.
6. **Типизированный Rust внутри, byte-ABI на границе (INV-06).** В одном процессе — Rust-типы и прямые вызовы; FFI/wasm — только на границе.
7. **Сначала паритет, потом улучшения (INV-07).** Перенос логики не меняет байты/поведение; оптимизации — отдельными шагами с векторами и бюджетами.
8. **Семантика — первый класс (INV-08).** Web — ARIA/DOM; Mobile — нативные a11y-семантики Compose/SwiftUI; Desktop future — `InteractionMap` + `SessionSnapshot`.
9. **Один владелец и один писатель на DTO (INV-09).** У каждого межслойного DTO ровно один крейт-владелец; соседи используют публичный тип; у изменяемого DTO ровно один слой-писатель.
10. **Бюджет — числовая цель и CI-гейт (INV-10).** Baseline снимает W0a; absolute — жёсткий гейт; `baseline × 1.10` — предохранитель; расхождение — блокер с планом.
11. **Сложность вводится под committed потребителя (INV-11).** Движок/продукт/ABI/релизный цикл — только при потребителе и триггере. Web Rust UI — committed Stage 2B; Mobile native — committed W9; Desktop — не вводится.
12. **Трек — часть контракта (INV-12).** Track A (web DOM) и Track M (native Mobile) имеют разные инварианты, швы и гейты. Track B (Desktop) — future, вне текущего плана. Stage 2A (transitional Next.js) и Stage 2B (Leptos) не смешиваются в одной модели.
13. **Гейт — ветка плана, а не сноска (INV-13).** Если решение принимается позже, обе ветки имеют записанный скоуп и DoD; безусловный DoD при открытом гейте запрещён.
14. **Статус — часть контракта (INV-14).** `committed` только для accepted ADR; proposed не маркируется committed; current/target не смешиваются; расхождение — блокер W0a.
15. **Документ не дублирует performance/estimate numbers (INV-15).** Бюджеты — `budgets.md`; оценки — `estimates.md`; LOC/import — generated `metrics.md`; security-параметры (TTL, nonce, write limits, KDF) — часть security-контракта и живут в security-спеке, не в `budgets.md`.
16. **Runtime-модель явная (INV-16).** Stage 2A web: один client-domain wasm-артефакт (`core`/`fscp`). Stage 2B web: shell (non-chat) и messaging (`chat`) — отдельные `wasm-entry` route groups (UI + domain). Mobile: native UI + Rust core; wasm UI отсутствует. Desktop shell: нет runtime до future ADR.
17. **DOM — default; canvas — Desktop-future (INV-17).** Web-экран идёт в DOM; canvas-островов на web нет. Desktop canvas — только при future ADR.
18. **Один browser auth edge на app origin (INV-18).** В production на каждый browser app origin ровно одна auth-поверхность: Social, Gov и messaging — отдельные origins/trust boundaries; messaging не является вторым auth edge (bridge token from shell only); Stage 1/2A — Next.js front-door; Stage 2B — Rust shell front-door. Внутри одного origin production dual-run auth запрещён. Next.js upstream — read-only; мутации только shell.
19. **Persisted state — один владелец и один формат (INV-19).** `fscp-client` — чистая FSM с явным `FscpState`; persistence — только `flora-client-fscp-state` через `ClientStateEnvelope`; `flora-client-chat` владеет chat UX/cache; `fscp-client` не зависит от `flora-client`.
20. **Контракты — в contracts-layer (INV-20).** Host-neutral contracts — `libs/*`; wire/domain — `products/*/crates/*-contracts`; generated schemas — `artifacts/contracts`; `apps/_shared` — только host-адаптеры/UI/drivers. Контракт не живёт в app/server-крейте.
21. **Один wasm-артефакт на route group (web) (INV-21).** `flora-client-web` — библиотека; Stage 2A — один client-domain артефакт; Stage 2B — shell и messaging `wasm-entry` — отдельные route groups; `apps/<App>/wasm-entry` — shell `cdylib`, messaging entry — `chat` `cdylib`. Mobile wasm UI отсутствует.
22. **Media auth — signed URL как bearer-capability (INV-22).** User content — отдельный media origin, short-lived signed URL; media-cookie не выпускается; `uid` — claim о владельце, не привязка; привязка к запросу — shell-прокси/fetch+`Authorization`.
23. **Key rotation — state machine (INV-23).** `ClientStateEnvelope` с `key_id` DEK; `ClientStateKeyMeta` аутентифицирована MAC; KEK→DEK; DEK per kind; rotation/limit/state per kind; `revision` монотонен; native — monotonic anchor, web — residual risk; FSCP restore без server check запрещён.
24. **Один BFF-контракт (INV-24).** Browser BFF-поведение задаётся `bff-contract`; Next.js Stage 1/2A и Rust shell Stage 2B проходят одни fixtures; SSE lifetime — bff, envelope — shell. Session CSRF не пересекает границу upstream; `RenderContext` несёт form-scoped single-use token.
25. **FSCP FSM получает время и RNG входом (INV-25).** `FscpInput { now, rng }`; purity CI запрещает `getrandom`, `rand::thread_rng`, `SystemTime::now`, `Instant::now` в `fscp-client`.
26. **Envelope AEAD/nonce фиксированы (INV-26).** `aead` определяет длину nonce: AES-GCM 12, XChaCha20 24; AAD включает `account_id`/`profile_id`; AEAD/MAC — адаптеры; cross-profile/account swap отклоняются.
27. **UI-субстрат — per platform (INV-27).** Web/Gov — Rust DOM (Leptos); Mobile — native Kotlin/Swift; Desktop — reserved, не разрабатывается. Доменная логика — Rust на всех.
28. **TS/React UI уходит; Kotlin/Swift UI — target Mobile (INV-28).** В `apps/social_web`/`apps/gov_web` нет hand-written TS/React UI для committed route list; в `apps/mobile` нет TS/Expo после `W9d`, но Kotlin/Swift UI-экраны разрешены и обязательны. TS — generated bindings, JS loader/SW, browser adapters, tests, tooling.
29. **Крипто-suite явный и гибридный (INV-29).** Wire/backup/media — FCS-2; FCS-1 retired by ADR-26; v2 — гибрид `X25519+ML-KEM-768`/`Ed25519+ML-DSA-65`; чистый PQ/классика запрещены; downgrade запрещён; `AES-256-GCM` — только web at-rest; смена suite — ADR.
30. **Mobile UI↔core — один FFI transport и один UI bridge contract (INV-30).** UI не получает токены/ключи/raw state; bridge DTO генерируются; второй UI↔core contract запрещён; прямой HTTP с токенами из UI запрещён. Background ABI — отдельная схема (`bridge-background`) под тем же FFI transport; это explicit exception, не второй UI contract. Critical event kinds не теряются (durable state; coalesce into snapshot); `state.snapshot`/resync обязателен.
31. **Desktop — reserved (INV-31).** `apps/social_desktop`/`apps/gov_desktop` (README-only), Desktop-крейты и волны не создаются; запуск — только new ADR after W7c/W9e; `desktop_track.md` — future reference, не план. FGCE engine и его bindings — существующий functional-продукт; INV-31 запрещает новые Desktop-крейты/волны, не существующий FGCE.
32. **Token lifecycle — один владелец на платформу (INV-32).** Web: access/refresh только в `__Host-` cookies; refresh — shell/BFF; `flora-client` web не хранит и не обновляет токены. Native: `flora-client` core владеет токенами через OS secure store; UI/bridge токенов не видят; `TokenStore`/`SessionTransport`; второй refresh запрещён.
33. **Next.js upstream — read-only (INV-33).** `UpstreamContext` разрешает только `GET`/`HEAD`/`OPTIONS` в route scope; мутации идут только через shell; `RenderContext` несёт form-scoped single-use token; session CSRF не покидает shell; inbound `X-Flora-*`/`Authorization`/cookies strip.
34. **FFI delivery — critical events без потери (INV-34).** Session/auth/state/chat state/key lifecycle события не теряются: critical state durable; event может coalesce в `state.snapshot`; producer не блокирует UI бесконечно (bounded wait/backpressure timeout); droppable kinds имеют счётчики; `state.snapshot`/resync и `generation` обязательны.
35. **Backup — RPO и restore drill (INV-35).** W0a фиксирует key-backup cadence/RPO; last-backup UX; restore drill со stale/offline backup; production envelope write gate включает RPO.

### 1.1. Термины

| Термин | Значение | Владелец / документ |
| --- | --- | --- |
| Track A | Web/Gov DOM: Stage 2A — Next.js transitional; Stage 2B — Leptos committed | §3; `stage2b_rust_ui.md` |
| Track M | Mobile native: Kotlin/Compose + Swift/SwiftUI + Rust core | §7.2; ADR-22 |
| Track B | Desktop future: FGCE/FGT/FGUI; не разрабатывается | `desktop_track.md`; ADR-22 |
| Route group | Web deployment entry, обслуживаемый одним `wasm-entry`; Stage 2A — route family (feed/messages), Stage 2B — shell (non-chat) + messaging (`chat`) — отдельные route groups; Mobile route group — native app module | §0.4, §7; ADR-20 §2 |
| Stage 1 / Stage 2A / Stage 2B | Stage 1 — contracts + BFF + один consumer; Stage 2A — Rust domain behind Next.js; Stage 2B — Leptos web UI + Rust shell | ADR-00/16/18 |
| W0a–W9e | Волны перехода | `transition.md` §11 |
| FGCE | Портативный 2D-движок композиции/растра; engine/bindings существуют; Desktop shell — future | `products/fgce/docs/fgce.md` |
| FGT | Текстовая stateful-библиотека; future Desktop | `desktop_track.md` §8 |
| FGUI | Сессия ввода; future Desktop | `desktop_track.md` §7 |
| FSCP | Flora Secure Communication Protocol: wire, crypto, server validator, client FSM | `documents/security/fscp.md` |
| FEP / FPP / FRC / FGP / FIRA / FSA | Functional-продукты: экономика, personhood, кодеки, governance, рекомендации, поиск | `documents/` |
| `fscp-client` | I/O-free клиентский FSM FSCP; транспорт подаёт Flora.Client | §8 |
| `flora-client-web` | Wasm-bindgen-библиотека клиентского домена для web; профили `core`/`fscp`/`chat`; один артефакт на route group; не UI-wasm и не `wasm-entry` | §8.1 |
| `wasm-entry` | Единственный web `cdylib` route group Stage 2B: Leptos UI + client domain | `stage2b_rust_ui.md` |
| `flora-client-ffi` | Native Rust core ABI для Mobile; UI path + background; C ABI/JNI/Swift; не wasm | §8.1; W9a |
| `flora-client-bridge-contracts` | Generated bridge command/event DTO из `artifacts/contracts/bridge`; Rust/Kotlin/Swift/TS; без логики | §8.1 |
| `flora-client-native` | Native adapters: file/MMKV, OS RNG, secure store; kernels — feature-gated adapter modules, base build без kernel deps | §8.1 |
| `flora-client-chat` | Чат-листы, organizer cache, mute, group preview; persistence через `flora-client-fscp-state` | §8.1 |
| `flora-client-host` | **Удалён из target rev 21.2.** Его роль выполняют native UI + `flora-client-ffi` + generated bridge DTO | §8.1 |
| `flora-ui` | Web design system (Leptos/Rust); Mobile использует `flora-tokens` + native components | §7.1/§7.2 |
| `flora-tokens` | Design tokens → Rust/CSS/Kotlin/Swift; SoT — `design/*.json` | §7.4 |
| `flora-ui-contracts` | Desktop-only future crate; в target rev 21.3 не создаётся | §4 |
| `view-id` | Host-neutral `NodeId` для web Stage 2B (hydration); future Desktop | `libs/view_id` |
| `render-contracts` | Host-neutral `ViewRenderer` для web Stage 2B; future Desktop | `libs/render_contracts` |
| `InteractionMap` | Семантическая карта Desktop future | `desktop_track.md` §6 |
| `FrameStamp` | `frame_id` + `view_generation` + `snapshot_generation`; Desktop future | `desktop_track.md` §5 |
| `FscpState` | Opaque, сериализуемый, версионируемый state FSCP FSM; persistence — `flora-client-fscp-state` | §8.1 |
| `ClientStateEnvelope` | `version` + `kind` + `revision` + `key_id` + `aead` + `nonce` + sealed payload; AAD — `account_id`/`profile_id`; owner — `flora-client-state` | §8.1/§8.3 |
| `ClientStateKeyMeta` | `kind`, `key_id`, `kek_id`, `mac_key_id`, `account_id`, `profile_id`, writes, limit, state; MAC; keyring per kind | `client_state_envelope.md` |
| `profile_id` | Storage namespace per origin: `social.web.v1`, `social.web.shadow.v1`, `gov.web.v1`, `messaging.<host>.v1`; не содержит user data | §8.3 |
| Committed route list | Web Tier 1 + Tier 2 non-chat ([ADR-29](documents/adr/adr_29_client_end_state.md)) + committed chat; Mobile committed routes (recorded at `W9a` start; signature waived 2026-12-09; Mobile section in `committed_routes.md`) + chat; Tier 3 — вне DoD | `committed_routes.md` |
| BFF-lite | Shell ставит Bearer из HttpOnly-cookie без server-side session store; поведение — `bff-contract` | ADR-06; §9.2 |
| `UpstreamContext` | Signed identity context от Rust shell к Next.js upstream: `aud=web-upstream`, TTL ≤ 30 s, без токенов | §0.5, §9.2 |
| `RenderContext` | Signed shell→Next.js render context: `form_token` (single-use, route/form-scoped), route scope, `request_id`; `RenderContext` TTL ≤ 60 s; session CSRF не входит | `web_upstream_trust.md` |
| `form_token` | Single-use CSRF token для конкретной no-JS формы (route + form id), TTL 30 min default / 60 min Gov long-form; `RenderContext` остаётся ≤60 s; binding — session/route/form/account/origin; anonymous — `session_id=none`/`account_id=none` | `web_upstream_trust.md` |
| `TokenStore` / `SessionTransport` | Платформенные traits: web — cookie/shell, token-free; native — OS secure store | `token_lifecycle.md` |
| `state.snapshot` | FFI command/event для resync после overflow/restart; несёт `generation` и полный state запрошенных kind | `ffi_abi.md` |
| `media-signing-contracts` | Shared DTO sign request/response; создаётся `W2a1s`; owner — media-owning modules | `signed_urls.md`; §5 |
| FCS-2 | Flora Crypto Suite v2: `X25519+ML-KEM-768`, `Ed25519+ML-DSA-65`, `XChaCha20-Poly1305`, `Argon2id`, 24-словная recovery; единственный suite после ADR-26 | ADR-21; ADR-26; §8.4 |
| M1 / M2 | Mobile native quality gates: M1 — shell + 2–3 native screens; M2 — full route list + chat + store | §7.2; `transition.md` |

**Алиасы имён.**

| Старое/разговорное | Канон rev 21.3 |
| --- | --- |
| `flora-client-core` (пакет) | `flora-client` + `flora-client-api-contracts` + `flora-client-request` + `flora-client-state` + `flora-client-fscp-state`; пакет удаляется в W9e |
| `flora-client-contracts` | `flora-client-api-contracts` + `flora-client-state`; `flora-client-request` — request-building |
| `flora-client-host` | удалён; native UI использует `flora-client-ffi` + `flora-client-bridge-contracts` |
| `flora-web` | удалён; композиция — `apps/social_web`/`apps/gov_web` |
| `apps/mobile/view` | удалён; native UI — `apps/mobile/android`/`ios` (target; current `apps/mobile/android`/`ios`) |
| `apps/mobile/wasm-entry` | удалён; Mobile wasm UI отсутствует |
| `apps/mobile/host` | native host glue (Kotlin/Swift); target — `apps/mobile/host`; без UI-экранов |
| `flora-client-server` | `flora-client-http` (transport-only; Stage 2B Rust shell/SSR) |
| `apps/_shared/render-contracts` | `libs/render_contracts` (host-neutral; Stage 2B) |

### 1.2. Non-goals

Committed scope (не non-goals): Rust web UI — Stage 2B (ADR-18); Mobile native UI + Rust core — W9 (ADR-22). В таблице — только вне committed scope.

| Не строим | Почему |
| --- | --- |
| Desktop product | Не разрабатывается; reserved; future ADR after W7c/W9e. |
| Web canvas-острова | Committed-сценарии выражаются DOM/CSS; интерактивный canvas — только future Desktop. |
| WebView/Tauri Mobile UI | Target Mobile — native UI; WebView/Tauri не входят; смена — superseding ADR. |
| Второй движок/растр | FGCE — единственный engine (future Desktop); расширения — через хост. |
| Отдельный `flora-web` | Композиция — `apps/social_web`/`apps/gov_web`; Stage 2B — app view. |
| FGCE/fgui на Mobile | Mobile UI — native Compose/SwiftUI; canvas — future Desktop ADR. |
| Server-side session store | BFF-lite: access/refresh в `__Host-` cookie, Bearer ставит shell. |
| Прямой кросс-origin перенос E2E-ключей | Messaging origin делает независимый unlock; plaintext/raw keys и non-extractable `CryptoKey` не покидают origin и не передаются через bridge/postMessage. Восстановление E2E-материала на новом origin/устройстве — только encrypted key-backup/device-recovery envelope, server-mediated, адресованный device public key, после approve active-устройства той же epoch (§9.2.2 п. 8). |
| Второй client runtime | Web — один client-domain wasm-артефакт; Mobile — native UI + FFI; второго runtime нет. Lazy crypto worker — только через accepted ADR с отдельным контрактом/бюджетом и явным exception; без ADR запрещён; fallback — route-group split. |
| Rust в Next.js SSR | Stage 2A SSR — тонкий TS над generated contracts; `flora-client-http` — Stage 2B Rust shell. |
| Привязка media URL к получателю | Signed URL — bearer-capability; привязка — shell-прокси/fetch+`Authorization`. |
| Offline-first/CRDT | Вне committed scope; клиентское состояние — `ClientStateEnvelope` + migration. |
| FCS-2 (v2 suite) | `P-FCS2` (ADR-21 + ADR-26); FCS-1 retired; v1 не читается и не пишется после `FCS2-G2`. |

### 1.3. Naming

**Правило (ADR-25, 2026-11-22): пути внутри репозитория — `snake_case`.** Каждый сегмент — lowercase ASCII letters/digits/underscore; запрещены `-`, uppercase, camel/Pascal; расширения — lowercase. Целевые имена: `apps/social_web`, `apps/gov_web`, `apps/mobile`, `apps/web` (transitional Next.js до `W7c`), `apps/gov` (transitional до `W8`), `apps/www`, `apps/_shared`, `products/flora_client`, `products/flora_social`, `products/fscp`, `products/fep`, `products/fpp`, `products/frc`, `products/fgp`, `products/fira`, `products/fsa`, `products/fgce`, `documents/adr/adr_22_platform_ui_substrates.md`, `infrastructure/flora_grpc/protos`.

**Shell names (domain + channel):** `social_web` — Social web shell; `gov_web` — Gov web shell; `mobile` — Social mobile shell; `social_desktop`/`gov_desktop` — reserved Desktop shells (README-only) до future ADR. `apps/www` — static apex, host-based exception. Домен Social живёт в `products/flora_social`, а не в `apps/*`.

| Сейчас (legacy) | Target (после `W6c`/P6-0) |
| --- | --- |
| `apps/web` | `apps/web` (transitional Next.js; removed at `W7c`) |
| `apps/gov` | `apps/gov` (transitional; removed at `W8`) |
| `apps/mobile` | `apps/mobile` (Expo/RN; removed at `W9d`) |
| `apps/www` | `apps/www` |
| `apps/social_web` | `apps/social_web` |
| `apps/gov_web` | `apps/gov_web` |
| `apps/Desktop` (удалён) | `apps/social_desktop` + `apps/gov_desktop` (reserved README-only) |

Правила:

1. **Пути — `snake_case` (ADR-25).** Новые каталоги/файлы не используют uppercase, дефисы, Pascal/camel; аббревиатуры — строчные (`web`, `mobile`, `fscp`); ADR-файлы — `adr_NN_slug.md`.
2. **Код — по конвенции языка.** Rust-типы/трейты — `PascalCase` (`FscpState`, `ClientStateEnvelope`), константы — `SCREAMING_SNAKE_CASE`, функции/модули — `snake_case`; TS-типы — `PascalCase`, переменные — `camelCase`. Lowercase путей не означает lowercase идентификаторов.
3. **Инструментальные имена — канонические.** `Cargo.toml`, `Cargo.lock`, `package.json`, `package-lock.json`, `tsconfig.json`, `next.config.ts`, `rust-toolchain.toml`, `deny.toml`, `Dockerfile`, `.gitignore`, `.gitattributes` сохраняют регистр, который ожидают инструменты; документация (`readme.md`, `agents.md`, `claude.md`) и legal (`license`, `notice.md`) — lowercase (поправка ADR-25 2026-12-12).
4. **Текущие пути — legacy до `W6c`/P6-0.** В репозитории сейчас `apps/web`, `apps/mobile`, `products/fscp`, `products/flora_social`, `documents/adr/ADR-*`; ссылки в документах указывают на фактические пути, пока не выполнена нормализация `W6c`/P6-0. Новые пути создаются сразу `snake_case`.
5. **Rename-волна — `W6c`/P6-0.** Требует `git mv` (на Windows — двухшаговый case-only rename), обновления `Cargo.toml` members, TS paths/imports, Gradle/Xcode/Expo, CI/scripts и всех markdown-ссылок; гейты — `node tools/check_path_names.mjs` с пустым baseline, `cargo metadata`, `cargo test --workspace`, `npm run ci`, `pwsh ./tools/validate_architecture_rust.ps1`, link-check; diff только пути/manifests/links. Слот: после стабилизации P4-1b/P5-3 и до `P6-1`/`W7b2a1`; не гейтится G2; mid-wave rename запрещён (ADR-25).
6. **Текущие и target-пути не смешиваются в одной таблице.** Execution-документы (волны/DoD/команды) используют текущие пути (`apps/mobile`, `apps/web`, `products/fscp`, `products/flora_social`); target-имена (`apps/social_web`, `apps/gov_web`, `apps/mobile`, `products/flora_social`, `products/flora_client`, `products/fscp`) — только в target-колонках/таблицах. При совместном упоминании — префикс `current:`/`target:`.

---

## 2. Целевой стек

| Слой | Стек | Комментарий |
| --- | --- | --- |
| Сервер | Rust (edition 2024), axum, sqlx, tokio, PostgreSQL `flora_core` | Ядро уже так; меняется судьба gRPC/protos и добавляется BFF. |
| Клиентский домен | Rust: `fscp-client`, `fscp-crypto`, `flora-client`, `flora-client-request`, `flora-client-state`, `flora-client-fscp-state`, `flora-client-api-contracts`, `flora-client-bridge-contracts`, `flora-client-chat`, `flora-client-web` (wasm, web), `flora-client-http` (Stage 2B), `flora-client-native`, `flora-client-ffi` (Mobile) | Один домен для web/mobile; UI не входит. |
| Криптография | `FCS-2` — единственный suite (`P-FCS2`, ADR-21 + ADR-26). `FCS-1` retired; v1 wire/backup/media не читаются после `FCS2-G2`. Нормативная спека — `fscp_v2.md`. | §8.4 |
| Web UI | Rust Leptos + wasm; `flora-ui` + `flora-tokens`; `apps/social_web/wasm_entry`/`apps/gov_web/wasm-entry` (shell, non-chat) + messaging origin `wasm-entry` (`chat`) | Stage 2B committed; Next.js/React — transitional до W7c/W8; DOM; JS — glue; shell и messaging origin — отдельные route groups/артефакты. |
| Mobile UI | Kotlin/Compose + Swift/SwiftUI; `apps/mobile/android`/`ios`; `flora-tokens` (Kotlin/Swift codegen); native host glue | Committed ADR-22; W9a–W9e; M1/M2; no WebView/Tauri. |
| Desktop UI | **Desktop shell не разрабатывается.** FGCE engine + bindings — существующий functional-продукт; FGT/FGUI — future reference | §4; `desktop_track.md` |
| Контракты | JSON Schema/OpenAPI → Rust/TS/Kotlin/Swift generated, checked-in | `flora-contracts-schema` (W0b); `contract-parity`; bridge schema; `media-signing-contracts` (W2a1s); FFI ABI — [`ffi_abi.md`](documents/security/ffi_abi.md) |
| Сборка | `cargo`, `wasm-pack`/`wasm-opt`; Gradle/Xcode для Mobile; Node — tooling/Playwright | TS UI transitional; Node не удаляется. |

**Runtime.** Stage 2A web: route family (feed/messages) грузит **один** client-domain wasm-артефакт (`flora-client-web`, профили `core`/`fscp`) и переходный Next.js UI. Stage 2B web: **shell route group** (non-chat) и **messaging route group** (`chat`) — отдельные `wasm-entry`/артефакты; `flora-client-web` остаётся библиотекой; per-route features — feature-состав внутри артефакта, а не отдельные deployment entries; Tier 1 feature set фиксируется в W0a; economy/personhood/FRC не входят в Tier 1 без отдельного commitment. Mobile: **native UI + native Rust core** (`flora-client-ffi`), wasm UI отсутствует. Desktop: runtime отсутствует до future ADR. **Новый web deployment entry — только ADR; второй артефакт в том же route group запрещён.**

**Матрица инвариантов по трекам:**

| Инвариант | Track A — Web DOM (committed) | Track M — Mobile native (committed) | Track B — Desktop (future) |
| --- | --- | --- | --- |
| UI | Stage 2A — Next.js transitional; Stage 2B — Leptos + `flora-ui` | Kotlin/Compose + Swift/SwiftUI | FGCE + `canvas-ui` (future) |
| Движок и растр | нет (DOM/CSS) | нет (native UI) | FGCE; future |
| Текст | браузер | native text/IME | FGT (future) |
| A11y | ARIA/DOM, axe + клавиатура | native Compose/SwiftUI a11y, VoiceOver/TalkBack | `InteractionMap` + AccessKit (future) |
| Layout | CSS + `flora-ui` Rust | native layout | `canvas-ui` (future) |
| Ввод/IME | браузер | native IME | `fgui` (future) |
| `unsafe` | JS-загрузчик/адаптеры | FFI/JNI/Swift-границы | host/адаптеры (future) |
| Гейты | G1/G2, Lighthouse, axe, Playwright | M1/M2, device lab, store review | future |
| Дизайн | CSS vars + `flora-tokens` + Rust `flora-ui` | `flora-tokens` → Kotlin/Swift + native components | future |
| Острова | нет | нет | future Desktop-only |

---

## 3. Слои и треки

```mermaid
flowchart TB
    subgraph server [Server — Rust]
        API["flora-api"]
        Shell["Rust shell (Stage 2B); Next.js transitional"]
        Social["Flora.Social + modules"]
        Functional["FIRA / FSA / FEP / FGP / FPP / FRC"]
        API --> Social
        Social --> Functional
        Shell --> API
    end

    subgraph domain [Клиентский домен — Rust]
        Contract["flora-client-api-contracts"]
        Bridge["flora-client-bridge-contracts"]
        Request["flora-client-request"]
        State["flora-client-state"]
        FscpState["flora-client-fscp-state"]
        Core["flora-client"]
        FSCP["fscp-client + fscp-crypto"]
        Chat["flora-client-chat (W2d)"]
        Web["flora-client-web — wasm (web)"]
        HTTP["flora-client-http — Stage 2B web"]
        Native["flora-client-native"]
        FFI["flora-client-ffi — Mobile"]
        Core --> Contract
        Core --> Request
        FscpState --> FSCP
        FscpState --> State
        Chat --> Core
        Chat --> FSCP
        Chat --> FscpState
        Web --> Core
        Web --> Request
        Web --> FSCP
        Web --> FscpState
        Web --> Chat
        HTTP -.-> Request
        Native --> Core
        FFI --> Chat
        FFI --> FscpState
        FFI --> Native
        FFI --> Bridge
    end

    subgraph clients [Clients]
        WebUI["Web/Gov shell: Leptos + wasm-entry (non-chat)"]
        MessagingUI["Messaging origin: Leptos + wasm-entry (chat)"]
        MobileUI["Mobile: Kotlin/Compose + Swift/SwiftUI"]
        DesktopUI["Desktop: social-desktop / gov-desktop reserved (future)"]
    end

    WebUI -->|"wasm-entry + REST/SSE"| Web
    WebUI -->|"SSR: Rust shell (Stage 2B) / Next.js transitional"| Shell
    MessagingUI -->|"wasm-entry (chat) + bridge token via shell"| Web
    MessagingUI -->|"REST/SSE via shell"| Shell
    Web -->|"REST/SSE via shell"| Shell
    MobileUI -->|"FFI + bridge"| FFI
    DesktopUI -.->|"future ADR"| Core
    HTTP -.->|"Stage 2B Rust shell"| API
```

Стрелка — «вызывает/зависит». Web: Stage 2A — один client-domain wasm-артефакт + transitional Next.js; Stage 2B — shell route group (non-chat) и messaging route group (`chat`) — отдельные `wasm-entry`; SSR — Rust shell (`apps/_shared/server`; thin `apps/social_web/server`/`apps/gov_web/server` binaries используют его и `ShellPolicy`, второй auth edge не создают). Next.js upstream — read-only `UpstreamContext`; мутации только shell. Mobile: native UI вызывает Rust core через `flora-client-ffi`; bridge DTO — `flora-client-bridge-contracts`; wasm UI отсутствует. Desktop: shell не разрабатывается, стрелка пунктирная — future ADR; FGCE engine/bindings существуют. Browser не ходит в `flora-api` напрямую. Track A и Track M не импортируют реализацию друг друга; обмен идёт через домен и contracts.

**UI-контракты.** Desktop-контракты (`ViewLayer`/`ViewNode`, `InteractionSource`, `FrameStamp`, `SessionSnapshot`/`SessionSource`, `SnapshotSource`, `InteractionMap`, `UiDecision`, `TextLayout`/`TextFrame`/`TextGeometryRef`) остаются future-reference в `flora-ui-contracts` (`libs/ui-contracts`); в rev 21.3 крейт не создаётся. Web Stage 2B их не импортирует. Mobile native использует generated bridge DTO, а не `flora-ui-contracts`.

**Stage 2B (web, committed).** Leptos DOM/SSR/hydration, shell/messaging `wasm-entry`, `flora-ui` Rust, `libs/view_id`, `libs/render_contracts`, `apps/_shared/server`; дизайн, волны и риски — [`stage2b_rust_ui.md`](documents/plan/stage2b_rust_ui.md).

---

## 4. Desktop — зарезервированное поле

**Desktop shell не разрабатывается в target rev 21.3.** Reserved shells: `apps/social_desktop` и `apps/gov_desktop`. Оба каталога содержат только README; кода нет до future ADR. `apps/_shared/canvas-ui`, `apps/_shared/ui-driver`, `apps/_shared/fgce-adapter`, `apps/_shared/text-adapter`, `libs/ui-contracts`, `libs/fgui`, `libs/fgm`, `libs/fgfx`, `libs/fgt`, `libs/a11y` не создаются и не входят в workspace. Волны `W3/W4/W5a/W5b/W6` не планируются. **FGCE engine (`products/fgce/crates/fgce`, `fgce-wasm`) и его generated bindings — существующий functional-продукт; rev 21.3 не создаёт новые Desktop-крейты/волны.**

Сохраняются архитектурные швы, чтобы future Desktop не потребовал пересборки web/mobile:

- FGCE — единственный engine композиции/растра; `deps = ∅`, `unsafe = forbid` в ядре; C ABI v3 не меняется. Engine и bindings уже существуют; Desktop shell/waves — нет.
- FGT — stateful-библиотека текста; FGUI — сессия ввода; `ui-driver`/`fgce-adapter`/`text-adapter`/`canvas-ui` — host-адаптеры; `flora-ui-contracts` — Desktop-only.
- `libs/view_id` и `libs/render_contracts` остаются host-neutral и используются web Stage 2B; Desktop future переиспользует их.
- `desktop_track.md` — future reference, не план. Его правила не блокируют web/mobile и не являются DoD.

**Условия запуска Desktop (future ADR):** named продукт/сценарий; выбор одного или обоих shell-ов (`social-desktop`, `gov-desktop`); отдельные оценки и ёмкость; `W7c`/`W9e` закрыты; design partner; security/a11y review; подтверждение, что Desktop не забирает ёмкость у web/mobile. До этого любые новые Desktop-крейты/волны — нарушение INV-31; существующий FGCE engine/bindings не является нарушением.

---

## 5. Швы и контракты

| Шов | Формат | Версионирование |
| --- | --- | --- |
| Web UI ↔ Client domain (Stage 2A) | wasm-bindgen bindings (`flora-client-web`), REST/SSE; generated TS-адаптер | semver `flora-client-web`; contract-parity |
| Web UI ↔ Client domain (Stage 2B) | прямые Rust-вызовы внутри `wasm-entry` (`flora-client-web` — Rust-библиотека); wasm-bindgen — только entry facade/JS glue/тесты | entry contract; semver `flora-client-web`; contract-parity |
| BFF ↔ Client domain | Stage 1/2A: Next.js BFF-lite + generated TS contracts + тонкий SSR-fetch без domain-логики; Stage 2B: `flora-client-http` (transport-only) — Rust shell; Next.js upstream — read-only `UpstreamContext` + form-scoped `RenderContext`, generated TS, без cookies/CSRF/domain-логики | `bff-contract`; `contract-parity`; `web_upstream_trust.md` |
| Mobile UI ↔ Client domain | Native UI → `flora-client-ffi` (C ABI/JNI/Swift) → Rust core; bridge command/event DTO из `flora-client-bridge-contracts`; `bridge_abi_version`/`ui_build_id`; bounded queue/backpressure/cancel; critical kinds not lost; event may coalesce into `state.snapshot`; resync; no secrets | FFI ABI + bridge schema; generated Kotlin/Swift/Rust; [`ffi_abi.md`](documents/security/ffi_abi.md) |
| Desktop ↔ Client domain | future: прямые Rust-вызовы | future ADR |
| Host ↔ FGCE/FGT/FGUI | future: Rust-вызовы/C ABI | future ADR |
| Contract schema | `artifacts/contracts/*.schema.json`; producer — server `*-contracts`; consumer — generated Rust/TS/Kotlin/Swift | schema version + `contract-schema` CI |
| FSCP atomic cutover | Rust `fscp-crypto` + `fscp-client` + `FscpInput { now, rng }` + `flora-client-fscp-state`; Rust-генераторы векторов | W1a+W1b+W2c1a; `W2c1b-security` / `W2c1b-chat` cleanup |
| Host ↔ Dehydrated state | `ClientCacheSnapshot` в HTML | версия + TTL; owner — `flora-client-api-contracts`; field allowlist — §8.3 |

| DTO | Владелец | Потребители |
| --- | --- | --- |
| Клиентские REST/SSE DTO, `ClientCacheSnapshot`, `ClientError` | `flora-client-api-contracts` | `flora-client`, `flora-client-request`, shell, web view-layer, native UI |
| `ClientRequest` (method/path/headers/body/errors) | `flora-client-request` | `flora-client`, `flora-client-web`, `flora-client-http`, `flora-client-ffi` |
| `ClientStateEnvelope`, `ClientStateKeyMeta` | `flora-client-state` | `flora-client`, `flora-client-web`, `flora-client-fscp-state`, `flora-client-chat`, `flora-client-ffi` |
| `bff-contract` | `artifacts/contracts/bff` (SoT); generated — `apps/_shared/server/schema` | Next.js Stage 1/2A, Rust shell Stage 2B, tests |
| FSCP wire | `fscp-contracts` | `fscp-client`, server validator |
| `FscpState` | `fscp-client` | `flora-client-fscp-state`, `flora-client-chat`, tests |
| Shell control-plane DTO | `artifacts/contracts/shell` (SoT); generated — `apps/_shared/server/schema` | shell, messaging origin, Next.js upstream, tests |
| `UpstreamContext` / `RenderContext` | `artifacts/contracts/shell` | Rust shell (writer), Next.js upstream (reader); read-only/form-scoped — [`web_upstream_trust.md`](documents/security/web_upstream_trust.md) |
| `FscpEpochCheck` | `flora-messaging-contracts` (owner); generated copy — `flora-client-api-contracts` | shell, `flora-api`, `flora-client` |
| Bridge command/event schema | `artifacts/contracts/bridge` (SoT); generated Rust/TS/Kotlin/Swift; Rust — `flora-client-bridge-contracts` | `flora-client-ffi`, native UI, tests |
| Push token registration/command | `flora-notifications` (server) + `flora-client-bridge-contracts` (generated bridge DTO) | native host, `flora-client-ffi`, tests |
| Media sign request/response | `media-signing-contracts` (`products/flora_social/crates/modules/media_signing_contracts`, W2a1s) | shell, native clients, media origin, tests |
| Entry ABI (web) | `apps/<App>/wasm-entry` (`entry-contract`) | JS loader/SW/browser adapters |
| FFI event/command envelope | `flora-client-ffi` | Kotlin/Swift native UI/host, tests |
| Desktop DTO | future `flora-ui-contracts` | future Desktop only |

**Писатели DTO.**

| DTO | Владелец | Писатель | Читатели |
| --- | --- | --- | --- |
| `ClientCacheSnapshot` | `flora-client-api-contracts` | shell SSR | wasm/web view-layer |
| `ClientStateEnvelope` / `ClientStateKeyMeta` | `flora-client-state` | per `kind`: `flora-client` → `session.meta`; `flora-client-fscp-state` → `fscp.profile`/`fscp.session`/`fscp.keyBackup`; `flora-client-chat` → `chat.cache`; `flora-client-web`/`flora-client-ffi` — транспорт, не писатель данных | adapters |
| `bff-contract` | `artifacts/contracts/bff` | active browser shell | tests, parity fixtures |
| `FscpState` | `fscp-client` | `fscp-client` (pure step) | `flora-client-fscp-state`, `flora-client-chat`, tests |
| Shell control-plane DTO | `artifacts/contracts/shell` | shell | messaging origin, Next.js upstream, tests |
| `UpstreamContext` / `RenderContext` | `artifacts/contracts/shell` | Rust shell | Next.js upstream |
| `FscpEpochCheck` | `flora-messaging-contracts` | `flora-messaging` (server) | shell, `flora-api`, `flora-client` |
| Bridge DTO/events | `artifacts/contracts/bridge` | `flora-client-ffi`/native core | native UI/host, tests |
| Push token/command | `flora-notifications` (server) + `flora-client-bridge-contracts` | native host | `flora-notifications`, tests |
| Media sign DTO | `media-signing-contracts` (W2a1s) | media-owning module | shell, native clients, media origin |
| Entry ABI (web) | `apps/<App>/wasm-entry` | entry facade | JS glue |
| FFI envelope | `flora-client-ffi` | `flora-client-ffi` | Kotlin/Swift host/UI |
| Desktop DTO | future `flora-ui-contracts` | future view-layer/fgui/ui-driver | future Desktop |

**Contract placement.** Host-neutral — `libs/*` (`view-id`, `render-contracts`); `libs/ui-contracts` — future Desktop only. Wire/domain — `products/*/crates/*-contracts`: `fscp-contracts`, `flora-client-api-contracts`, `flora-client-state`, `media-signing-contracts` (`products/flora_social/crates/modules/media_signing_contracts`, создаётся в `W2a1s`). Generated schemas — `artifacts/contracts/**`; shell SoT — `artifacts/contracts/shell`; BFF SoT — `artifacts/contracts/bff`; bridge SoT — `artifacts/contracts/bridge`; generated code — `apps/_shared/server/schema`, `flora-client-bridge-contracts`, Kotlin/Swift bindings. `apps/_shared` содержит только host-адаптеры/UI/drivers (`server`, `ui`, `tokens`) и не владеет контрактами; канонический путь — `apps/_shared/server` (не `apps/_shared/web/server`). `apps/mobile/host` — native host glue, не contracts. **ABI-исключение:** bridge command/event schema — SoT `artifacts/contracts/bridge`; bridge DTO — generated-крейт; ABI-конверты (`bridge_abi_version`/`FFI_ABI`) живут с ABI-крейтами (`flora-client-ffi`), не являются доменными контрактами. Prose-спеки: [`web_upstream_trust.md`](documents/security/web_upstream_trust.md), [`origin_bridge.md`](documents/security/origin_bridge.md), [`csp.md`](documents/security/csp.md), [`ffi_abi.md`](documents/security/ffi_abi.md), [`token_lifecycle.md`](documents/security/token_lifecycle.md).

`flora-client-api-contracts` — REST/SSE DTO генерируются из JSON Schema/OpenAPI серверных `*-contracts`; `FscpEpochCheck` — generated copy из `flora-messaging-contracts`. `flora-client-state` — hand-authored envelope/key-meta; секретный storage-контракт не линкуется в shell/SSR. `flora-client-request` — hand-authored request-building без I/O. Producer серверных схем — `backend/crates/flora_contracts_schema` (создаётся в W0b): схема из `schemars` → `artifacts/contracts/*.schema.json`; `typify` — Rust; TS/Kotlin/Swift — из той же схемы; generated checked-in; CI `contract-schema` перегенерирует и падает на diff; `build.rs` не генерирует контракты и не ходит в сеть; `artifacts/contract-fixtures/**` — regenerate-only. HTTP DTO из `flora_auth/src/http/mod.rs` переносятся в `flora-auth-contracts` (W2a1s); `media-signing-contracts` создаётся там же. Ручное зеркало после W2a1 запрещено. Каждый тип имеет provenance: `generated` или `hand-authored`; смешивать в одном файле запрещено.

**Generated-type fidelity.** Schema-diff проверяет форму, а не поведение. W2a1 добавляет round-trip фикстуры на каждый generated тип: `serde` serialize/deserialize, enum-теги, optional/unknown fields, даты/числа; расхождение — fail. Для Kotlin/Swift — эквивалентные round-trip fixtures на bridge DTO.

**Contract versioning.** `flora-client-api-contracts`, `flora-client-bridge-contracts`, `flora-client-state` — semver: additive-only in major, `#[non_exhaustive]`, unknown fields tolerated, N/N−1 совместимость и deprecation window; schema version в `artifacts/contracts/*.schema.json`. `bff-contract`, `shell-contract`, `UpstreamContext`/`RenderContext` и bridge schema — versioned (`bff_version`/`shell_version`/`schema_version`/`bridge_abi_version`), N/N−1 + deprecation window; mixed-version matrix — `contract-schema` CI. Владелец изменения — архитектор экосистемы + владелец потребителя; breaking — новый major + consumer migration; ручное зеркало запрещено.

Правило: **пересекает границу только значение или read-only порт**. Внутри Rust — типы, прямые вызовы и заимствование на время вызова; byte-ABI и указатели — только на границе wasm/FFI/C ABI.

---

## 6. Один кадр (Desktop future)

Frame-цикл, порядок кадра, scroll/caret и golden-фикстура остаются future-reference в [`desktop_track.md`](documents/plan/desktop_track.md) §4–§5. В target rev 21.3 Desktop shell не разрабатывается; инварианты сохраняются для future ADR: `ui-driver` фиксирует порядок кадра; `Snapshot` запрашивается после view-tree/motion и до сессии; `ViewLayer` читается один раз; второй `Vec<Node>` не материализуется; `InteractionMap` + `Snapshot` публикуются одной frame transaction с retry bound; stale-map fallback запрещён; `view_generation` растёт на layout-affecting изменения (resize/font/locale/theme/DPI). Web/Mobile этот цикл не используют.

---

## 7. Клиенты

### 7.1. Web — Leptos + Rust core (committed)

**Target Stage 2B:** Web/Gov UI — Rust (Leptos primary; Dioxus — contingency after spike, ADR-20 §10), SSR/hydration — Rust shell, `wasm-entry` — один route-group `cdylib` **на route group**: shell (non-chat) и messaging (`chat`) — отдельные артефакты. Next.js/React UI — переходный слой Stage 1/2A и удаляется per-route до `W7c`/`W8`. Next.js upstream — read-only `UpstreamContext`; мутации только shell; session CSRF не покидает shell. JS — только glue. Детали — [`stage2b_rust_ui.md`](documents/plan/stage2b_rust_ui.md), [`web_upstream_trust.md`](documents/security/web_upstream_trust.md).

- **UI.** Rust DOM: текст, формы, навигация, лента, чат, профили, Gov, a11y, IME, зум, find-in-page, SEO — браузерные обязательства Rust UI. Музыкальная визуализация — DOM/SVG; canvas-островов нет. Production chat — Leptos UI в `W7b2a2`.
- **Домен.** `flora-client-web` — wasm-bindgen-библиотека с профилями `core` (транспорт/session/storage, token-free) и `fscp` (FSCP crypto/FSM + `flora-client-fscp-state` для chat); `chat` — messaging route group. Leptos UI вызывает библиотеку напрямую внутри `wasm-entry`; generated bindings — для JS-glue/тестов. Сборка запросов — `flora-client-request`; web-адаптер — только I/O. Web-токены — только `__Host-` cookies, refresh — shell; [`token_lifecycle.md`](documents/security/token_lifecycle.md).
- **BFF.** Stage 2B — Rust shell на `apps/_shared/server` + thin `apps/<App>/server` binary; `bff-contract` parity; `__Host-` cookies, CSRF, proactive refresh, 401 replay только для `GET`/`HEAD`/`OPTIONS`, refresh rotation/reuse detection. Shell — единственный refresh owner на web; `flora-client` не обновляет токены. Next.js BFF-lite — transitional до per-route cutover; production dual-run auth запрещён.
- **Auth edge cutover.** Rust shell — front-door с W7a. Next.js для немигрированных маршрутов — read-only upstream renderer: shell снимает browser cookies, подписывает `UpstreamContext` (read-only) и проксирует `GET`/`HEAD`/`OPTIONS` data calls через `/_internal/upstream/*`; Render path — signed `RenderContext` с form-scoped single-use token. Shell strip-ит inbound `X-Flora-*`/`Authorization`/cookies; upstream HTML — allowlist-rewriter + fuzz. Next.js не ставит cookies/CSP/CSRF и не ходит в `flora-api` напрямую; после per-route cutover маршрут удаляется из Next.js. W7a rollback — previous Next.js front-door + cookie/CSRF fixture; stop/go metrics; rollback ≤ 5 min.
- **Wasm-вход и сборки.** Stage 2B: shell и messaging — **разные** `wasm-entry` route groups; `apps/<App>/wasm-entry` (shell) и messaging entry (chat) — отдельные `cdylib`; `flora-client-web` — библиотека. Stage 2A: route group грузит один client-domain артефакт (`core`/`fscp`); приложение может собрать несколько route-group артефактов. Domain wasm-bindgen exports — feature-gated; production `wasm-entry` exports only entry facade. Загрузчик: SHA-256 manifest checked-in; hash-pin до `instantiate`; SRI — для JS-загрузчика; SW кэширует versioned URL и не смешивает версии. Размер — `budgets.md`.
- **Гейты.** G1/G2 — quality gates, включая a11y/IME/SEO; hydration contract; `flora-ui`/`flora-tokens` — critical path; capped remediation; детали — `stage2b_rust_ui.md`. **G2** включает navigation budget; **cache policy зафиксирована в W0a:** `ClientCacheSnapshot` — единственный client-side cache (dehydrated SSR snapshot); persisted projections (`fscp.*`, `chat.cache`) — state, не cache; default — snapshot для authenticated routes; opt-out только решением W0a с измеренным TTFB/LCP бюджетом; public/SEO — streaming без snapshot; client-side read-through cache не вводится; server-side read-through допустим только для public/non-user data с public-only cache key; молчаливый no-cache default запрещён. G2 только валидирует бюджет; смена cache model — ADR. Tier 1 feature set фиксируется в W0a; economy/personhood/FRC — не Tier 1 без отдельного commitment. Browser budgets: Chromium + WebKit/Firefox regression/residual — `budgets.md`, `csp.md`.

**Правило выбора UI.** Web/Gov — Leptos; Mobile — native Kotlin/Swift; Desktop — reserved. Canvas-островов на web нет.

### 7.2. Mobile — native UI + Rust core (committed by ADR-22)

**Решение.** Mobile UI — native: Kotlin/Compose на Android, Swift/SwiftUI на iOS. Rust core — единственный владелец auth/session/fscp/state/secure storage. `flora-client-ffi` — UI path и background ABI; `flora-client-bridge-contracts` — generated command/event DTO; один bridge contract. WebView/Tauri UI отсутствуют. Expo/RN — transitional до `W9d`; после — удаляются.

| Слой | Ответственность |
| --- | --- |
| `apps/mobile/android` | Kotlin/Compose UI: экраны, навигация, layout, Android-специфичные жесты; `flora-tokens` Kotlin; Android a11y/IME |
| `apps/mobile/ios` | Swift/SwiftUI UI: экраны, навигация, layout, iOS-специфичные жесты; `flora-tokens` Swift; iOS a11y/IME |
| `apps/mobile/host` | Kotlin/Swift host glue: lifecycle, permissions, camera, push, audio, files, secure storage, background, packaging; без UI-экранов |
| `apps/mobile/modules` | Native modules: camera/push/audio/files/background plugins; store-facing capabilities |
| `flora-client-ffi` | Rust core ABI: auth/session/fscp/state/secrets; command/event/cancel/backpressure; feature `chat` — W9c2; no wasm |
| `flora-client-bridge-contracts` | Generated bridge DTO из `artifacts/contracts/bridge`; Rust/Kotlin/Swift/TS; без логики |
| `flora-client-native` | Native adapters: file/MMKV, OS RNG, secure store; kernels — feature-gated adapter modules, base build без kernel deps |

- **Один core.** Rust core — единственный владелец секретов и session/chat state. UI не получает токены/ключи; bridge — единственный путь UI → core; прямой HTTP с токенами из UI запрещён. Native core владеет access/refresh через OS secure store; `TokenStore`/`SessionTransport`; [`token_lifecycle.md`](documents/security/token_lifecycle.md).
- **Один bridge contract.** `artifacts/contracts/bridge` — SoT; FFI — единственный транспорт; generated Kotlin/Swift/Rust; второй UI↔core contract запрещён; `flora-client-ffi` вызывается только из native UI/host, не из wasm. Background использует `bridge-background` schema под тем же transport; это explicit exception для background, не второй UI contract.
- **Push/device token.** `flora-notifications` — server owner FCM/APNs; native host регистрирует/ротирует device token; bridge command `push.register`/`push.unregister` (generated DTO); payload — allowlist (ids/type, без plaintext), deep-link validation, dedupe/tag; logout/account switch — unregister + token revoke. Contract owner — `flora-notifications` + Mobile host; W9b/M2 gate.
- **Native security.** OS keystore/secure enclave; app sandbox; no WebView for user content; deep link/intent validation; markdown allowlist-sanitizer; FFI payload validation; no secrets in UI; wipe on logout/account switch; screenshot protection — по продукту; certificate pinning — по продукту.
- **Native a11y/IME.** Compose/SwiftUI semantics; VoiceOver/TalkBack; IME, selection, focus, RTL, zoom; parity-matrix screen × behavior на реальных устройствах; M1/M2 gates.
- **События и команды.** Bridge — versioned envelope, `request_id`, completion/reject, bounded queue, backpressure, cancel; payload — DTO; `bridge_abi_version`/`ui_build_id` handshake; incompatible pair не запускается. Critical kinds не теряются (durable state; coalesce into snapshot); droppable — счётчики; `state.snapshot`/resync; [`ffi_abi.md`](documents/security/ffi_abi.md).
- **Сборка и store.** Gradle/Xcode; Android/iOS runners; store review; APK/IPA packaging; native modules — host plugins; Expo/RN removal — W9d.
- **W9.** W9a core/FFI + bridge + native shell skeleton → W9b native modules → W9c1 auth/tabs (M1) → W9c2 messages → W9c3 feed/profile/settings (M2) → W9d cutover/Expo removal → W9e TS removal. W9 committed; M1/M2 — quality gates.
- **Бюджеты.** `mobile-ref`/`mobile-low-end`: cold start, INP, memory, app size, crash-free, host glue; [`budgets.md`](documents/perf/budgets.md).
- **Откат.** Native UI parity/perf — capped remediation (≤2 цикла), затем продуктовое решение; возврат к WebView — только superseding ADR.
- **Security updates.** Server-side min supported app version + feature/route kill switch; forced update для security-критичных версий; staged rollout + crash-free gate; store review SLA. W9a/M1 DoD; residual — ADR.

Это дорогой этап: два UI-кодбейза (Kotlin + Swift) и device lab. Делать после Stage 2A; M1 перед расширением экранов. Expo/RN остаётся transitional до `W9d`.

### 7.3. Desktop — reserved

См. §4. Desktop не разрабатывается; reserved shells — `apps/social_desktop`/`apps/gov_desktop` (README-only); Desktop-крейты не создаются; `desktop_track.md` — future reference. Запуск — только new ADR after W7c/W9e.

### 7.4. View-layer, layout и i18n

- **Track A (web):** Leptos view-layer; layout — CSS; компоненты — `flora-ui`; i18n/RTL — Rust view-layer; ARIA — DOM. Stage 2A — transitional Next.js UI; `flora-ui`/`render-contracts` — Stage 2B.
- **Track M (Mobile):** native view-layer: Compose/SwiftUI screens; layout — native; i18n/RTL — native; a11y — Compose/SwiftUI semantics. `flora-tokens` генерирует Kotlin/Swift constants; `flora-ui` не используется.
- **Track B (Desktop):** future; `canvas-ui`/fgui/fgt не создаются.
- **Дизайн-токены:** `design/grid.json` + `design/colors.json` — SoT; `flora-tokens` генерирует Rust, CSS, Kotlin, Swift; `flora-ui` (web) и native components (Mobile) потребляют сгенерированные токены. Parity-тест CSS ↔ Rust ↔ Kotlin ↔ Swift проверяет только генерируемое. ADR-04 (design SoT) принимается в W0a; W6b и W9a зависят от него; Mobile token codegen — W9a.
- **Client trellis (ADR-28):** размещение web/Gov/mobile — [`client_trellis.md`](documents/design/client_trellis.md); рёбра по умолчанию на fine-клетках, nudge — только явный ledger; `libs/flora_trellis` — build/CI-валидатор, не runtime; FGCE-движок в UI-путь не входит; edge-паритет — `trellis:conformance` (0 edge mismatches), screenshot-паритет — отдельный `visual_parity`.
- **i18n/l10n:** web — строки/локаль в Rust view-layer (`flora-ui`); Mobile — native resources (Android strings / iOS Localizable); плюрализация, даты, числа и RTL — на платформе; тесты RTL/плюрализация/длинные строки/fallback-локаль. **i18n SoT — ICU MessageFormat 1 subset** (`plural`/`selectordinal` + placeholders; `select` — generated per-case keys; числа/даты/валюты — platform formatters; markup в сообщениях запрещён): каталоги `i18n/<locale>/*.json`; codegen Rust typed keys + subset formatter (`flora-ui`), Android `strings.xml`/`plurals`, iOS `Localizable.strings`/`.stringsdict`; generated checked-in, ручные правки fail; fallback `ru → en`, missing key — build failure. Gate `i18n-parity`: en/ru/ar, plural categories zero/one/few/many/other, placeholders, RTL, long strings, fallback; новый язык — full catalog + green parity + signed review (web + mobile + design). W0a decision (2026-11-15) для W6b и W9a/M1.

### 7.5. Остаток TS

W0b первым шагом фиксирует allowlist **только hand-written** `.ts/.tsx` (например, `products/*/ts`, `bindings/ts`, `*_test.ts`, конфиги); allowlist-гейт включается после этого шага. Generated wasm-bindgen `.js`/`.d.ts` и JS-загрузчик ведутся отдельным generated-списком; CI различает generated и hand-written. **Гейты:** (1) новый hand-written `.ts/.tsx` вне allowlist — red; (2) hand-written `.js/.jsx` — отдельный allowlist (JS glue only); (3) **Kotlin/Swift UI не является residual:** UI-экраны в `apps/mobile/android`/`ios` разрешены; allowlist — host glue и generated bindings; (4) import-level gate — allowlisted web UI-файлы не импортируют contracts/request/state/fscp/chat или fetch/auth/FSCP-модули; (5) per-file LOC ratchet. CI jobs: `ts-allowlist`, `js-allowlist`, `native-bridge-allowlist`, `ts-import-boundary`. **Stage 2A:** Next.js UI — переходный, allowlist сохраняется. **Stage 2B:** 0 production hand-written TS/React UI в `apps/social_web`/`apps/gov_web` для committed route list. **W9d/W9e:** 0 TS/Expo в `apps/mobile`; Kotlin/Swift UI — target; `products/fscp/ts` (target `products/fscp/ts`) removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` removed at W9e. No residual TS для committed route list.

| Остаток TS | Куда уходит | Волна |
| --- | --- | --- |
| `flora_client_core/src/contracts` | `flora-client-api-contracts` + `flora-client-state` + `flora-client-request` | W2a1 |
| `flora_client_core/src/api` | `flora-client-request` + `flora-client` core; `flora-client-http` — Stage 2B | W2a2 |
| `flora_client_core/src/auth` | contracts; session state без токенов; `TokenStore`/`SessionTransport`; `accountSettings`/`privacySettings` — view-layer | W2a1/W2b2 |
| `flora_client_core/src/signals`, `presence`, `telemetry` | модули `flora-client` | W2c2 |
| `flora_client_core/src/storage` | `flora-client` + `flora-client-fscp-state` + адаптеры | W2c2 |
| `flora_client_core/src/crypto` | RustCrypto (FCS-1); `ml-kem`/`ml-dsa` — feature `fcs2`; SoT — W2c1a; TS removal — `W2c1b-security` | Stage 2A/2B |
| `flora_client_core/src/fscp` | `fscp-client` + `flora-client-fscp-state` + `flora-client-web` профиль `fscp`; после `W2c1b-security` — wasm-backed facade для residual chat/Mobile до W9d, без TS crypto/FSM | W2c1a; TS crypto/FSM removal `W2c1b-security`; facade removal — W9d |
| `flora_client_core/src/messaging` | `flora-client-chat` | W2d |
| `flora_client_core/src/economy` | FEP: `flora-economy-crypto` + `flora-economy-wasm` + тонкий wrapper | W2d |
| `flora_client_core/src/personhood` | FPP wasm (`fpp-core`) + тонкий wrapper | W2d |
| `flora_client_core/src/frc_i` | `frc-i` (pure kernel) / `frc-i-wasm` (adapter) | W2d |
| `flora_client_core/src/display` | Rust view-layer (web) / native view-layer (Mobile) | Stage 2B / W9c |
| `packages/flora_design` | visual reference; `flora-tokens` + `flora-ui` (web) + native tokens (Mobile) | W6b / W9a |
| цветовые токены (`globals.css` + `flora_theme_tokens.ts`) | `design/*.json` → CSS/Rust/Kotlin/Swift; parity-тест | W6b / W9a |
| `apps/web/lib/*Api.ts`, `lib/auth.ts` | `flora-client-web` + `flora-client-request` + Leptos UI | W2a2/W2b2; UI — W7b2a2 |
| `apps/web/lib/session_store.ts`, `lib/flora_api_proxy.ts` | BFF-lite + `bff-contract`; Rust shell — W7a | W2b1 / W7a |
| `apps/web/lib/api_client.ts`, `authorized_fetch.ts`, `realtime_api.ts` | `flora-client-web` + `flora-client-request` + Leptos UI | W2a2/W2b2; UI — W7b2a2 |
| `apps/web/lib/**` (кэши, media, `frc*`, view-helpers) | Rust view-layer / browser adapters | W7b2a2–W7c |
| `apps/gov/lib/flora_api_proxy.ts` | Rust shell + `flora-client-web` | W7a/W8 |
| `products/fscp/ts` | `fscp-client` + `fscp-crypto`; атомарный cutover W2c1a; удаление `W2c1b-security` | Stage 2A/2B |
| `products/frc/ts` | Rust wasm bindings | W2d (consumer) / W9e (removal) |
| `products/fgce/bindings/ts` | existing generated bindings; no new Desktop work; W9e removal only when no supported consumer, иначе deferred residual с owner/date; generated list | W9e (conditional) |
| `apps/mobile` (Expo/RN) | Native Kotlin/Compose + Swift/SwiftUI + `flora-client-ffi` + host glue | W9a–W9e |
| `@flora/client-core` (пакет) | FSCP subpath — wasm-backed facade после `W2c1b-security` до W9d; package removal at W9e when no supported residual consumer; residual — split/deferred с owner/date | `W2c1b-security` / W9e |
| `*_test.ts`, конфиги | удаляются вместе с потребителем | по волнам |

**Пути в таблице:** левая колонка — current-пути (execution), правая — target-назначение; таблица не является target-списком. Execution-документы и волны используют current-пути (`products/fscp/ts`, `apps/mobile`); при смешении — префикс `current:`/`target:` (§1.3 правило 6).

`apps/www` — статика (`public/index.html`, `/health`), TS не содержит и в миграции не участвует; после W9e её отдаёт nginx.

`apps/web/lib` — объём — `metrics.md`; inventory — W0b deliverable (файл создаётся в W0b; до этого ссылка не поддерживается). Allowlist W0b не может считать `apps/web/lib` «остатком view-layer» целиком: сессия уходит в W2b1, транспорт/auth/storage — в Stage 2A, кэши/media/frc/view-helpers переезжают в Rust view-layer/adapters до `W7c`; TS остаётся только glue.

**Residual routes (Tier 3).** После `W7c` Rust shell — единственная browser auth edge **на каждом app origin**; Next.js, если остаётся, — read-only upstream renderer за shell. Tier 3 — вне 0-TS/Next.js-removal DoD; `W7b2a1` мигрирует Tier 1 + Tier 2 non-chat ([ADR-29](documents/adr/adr_29_client_end_state.md)); Tier 3 — upstream до отдельного commitment. Residual требует signed acceptance и compromised-upstream test; session CSRF не передаётся upstream.

---

## 8. Домен клиента на Rust

| Сегодня (TS) | Целевое (Rust) | Примечание |
| --- | --- | --- |
| `products/fscp/ts` (**SoT**) | `fscp-client` (FSM) + `fscp-crypto` | Перенос 1:1 по test vectors; модули `conversationSession`, `group`, `chatOrganizer`, `keyBackup`, `deviceRecovery`, `loginHandoff`, `unlockFlow`, `recoveryPhrase`, `syncOnLogin`, `franking*`, `notificationPreview` входят в parity matrix; SoT — W2c1a; TS removal — `W2c1b-security` |
| `packages/flora_client_core/src/api` | `flora-client-request` + `flora-client`; `flora-client-http` — Stage 2B I/O | Клиентские DTO — в `flora-client-api-contracts`; формы сверяются с `artifacts/contract-fixtures` |
| `.../auth` (`types`, `api`) | `flora-client-api-contracts` + `flora-client` | Session/auth DTO; web token-free (refresh — shell); native tokens — `flora-client` core + OS secure store; invariants — `architecture.md` §4.1 / `token_lifecycle.md` |
| `.../auth` (`accountSettings`, `privacySettings`, `birthDateMask`) | TS view-layer (Stage 2A) / Leptos view-layer / native view-layer | Формы/валидация/маски — не домен транспорта |
| `.../signals`, `presence`, `telemetry` | те же модули `flora-client` | SSE-клиент, backoff, reconnect; W2c2 |
| `.../storage` | `flora-client` + `flora-client-state` + `flora-client-fscp-state` + платформенный адаптер | IndexedDB (web), MMKV/файл (native) — за trait-швом; W2c2 |
| `.../crypto`, libsodium, @noble/post-quantum | RustCrypto + `ml-kem` | wasm/native-совместимые pure-Rust крейты; один RNG на платформу; SoT — W2c1a; TS removal — `W2c1b-security` |
| `.../fscp` | `fscp-client` + `flora-client-fscp` (bootstrap/sync) + `flora-client-fscp-state` + `flora-client-web` профиль `fscp` / `flora-client-ffi` feature `chat` | W1a/W1b/W2c1a; TS removal — `W2c1b-security`; chat profile — W2d (domain), production chat — W7b2a2, TS removal — `W2c1b-chat` |
| `.../messaging` | `flora-client-chat` | Доменный клиент чата; organizer wire/revision/AAD — `fscp-client`; чат владеет кэшем/UX; W2d |
| `.../economy` | `flora-economy-crypto` + `flora-economy-wasm` + тонкий wrapper | TS-зеркало LIV удаляется; векторы — `documents/test-vectors/fep/`; W2d |
| `.../personhood` | `fpp-core` + wasm-сборка + тонкий wrapper | TS-зеркало FPP удаляется; W2d |
| `.../frc_i` | `frc-i` + `frc-i-wasm` | Общий wasm-биндинг; W2d |
| `.../display` | Leptos view-layer (web) / native view-layer (Mobile) | `floraThemeTokens` — design-пайплайн; W6b/W9a |
| `apps/web/lib/fscp` (дубль) | удаляется после Stage 2A | Веб переходит на общий Rust-крейт через `fscp`-профиль |

### 8.1. `flora-client`: core + адаптеры

`flora-client` — семейство крейтов:

| Крейт | Роль | Зависимости |
| --- | --- | --- |
| `flora-client-api-contracts` | REST/SSE DTO, ошибки, формы, `ClientCacheSnapshot` | только внешние |
| `flora-client-bridge-contracts` | Generated bridge command/event DTO из `artifacts/contracts/bridge`; Rust/TS/Kotlin/Swift codegen checked-in | только внешние |
| `flora-client-request` | Request-building: URL/заголовки/body/ошибки, пагинация; без I/O. Единственный источник формы запроса для web/native/SSR | `flora-client-api-contracts` |
| `flora-client-state` | `ClientStateEnvelope`, `ClientStateKeyMeta`, state-ошибки; envelope/AAD/rotation; keyring `kind -> ClientStateKeyMeta`; `StateStore` + `MigrationRegistry`; shadow namespace; `Aead`/`Mac` traits; без I/O | только внешние |
| `flora-client-fscp-state` | Persistence `FscpState` и profile/key-backup metadata в `ClientStateEnvelope` (`kind: fscp.profile`/`fscp.session`/`fscp.keyBackup`); единственный владелец FSCP-state; миграции `fscp.*` | `fscp-client`, `flora-client-state` |
| `flora-client` | Core: auth/session **state**, SSE, telemetry, backoff; persisted `session.meta` через `flora-client-state`; I/O-free traits. Web не хранит/не обновляет токены; native владеет токенами через `TokenStore`/`SessionTransport`. Без FSCP и доменных kernels | `flora-client-api-contracts`, `flora-client-request`, `flora-client-state` |
| `flora-client-web` | Wasm-bindgen-библиотека клиентского домена для web; профили `core`/`fscp`/`chat`; `core` — token-free; `chat` — messaging entry; fetch, EventSource/SSE, IndexedDB, WebCrypto/getrandom; wasm-шимы kernels | `core` — `flora-client`, `flora-client-request`, `flora-client-state`; `fscp` — + `fscp-client`, `flora-client-fscp-state`; `chat` — + `flora-client-chat`; wasm-шимы, `web-sys`/`js-sys` |
| `flora-client-http` | Transport-only адаптер для Rust shell/SSR Stage 2B: reqwest, server-side fetch; cookie/Bearer ставит shell; адаптер cookie jar не владеет. Без FSCP и клиентского состояния | `flora-client-request`, `flora-client-api-contracts` |
| `flora-client-native` | Нативные адаптеры: файл/MMKV, OS RNG, secure store, `TokenStore`/`SessionTransport`; FSCP facade composition (P7-1a: orchestration `flora-client-fscp` поверх native-портов, чтобы FFI не видел FSCP напрямую); kernels — feature-gated adapter modules, base build без kernel deps | `flora-client`, `flora-client-fscp` (facade composition); optional features: `economy` → `flora-economy-crypto`, `personhood` → `fpp-core`, `frc` → `frc-i` |
| `flora-client-ffi` | Native core ABI для Mobile: UI path + background/native modules; session/state/chat events; command/cancel/backpressure; critical kinds not lost; event may coalesce into `state.snapshot`; resync; feature `chat` — W9c2; no wasm; bridge command/event DTO — `flora-client-bridge-contracts`; FFI envelope — owner `flora-client-ffi` | `flora-client-native`, `flora-client-fscp-state`, `flora-client-bridge-contracts` (bridge DTO); feature `chat` добавляет `flora-client-chat` |
| `flora-client-chat` | Чат-листы, organizer cache (wire/revision — `fscp-client`), mute, group preview; `chat.cache` — через `flora-client-state` (`StateStore`); `fscp.*` — через `flora-client-fscp-state` | `flora-client`, `fscp-client`, `flora-client-state`, `flora-client-fscp-state` |
| `flora-client-fscp` | FSCP-транспорт/оркестрация: `bootstrap` (resolve material on device, key-backup ensure/restore), `syncOnLogin`, keys storage/upload, epoch check (клиентская половина, §6 `client_state_envelope.md`); I/O-free — всё побочное через порты (`E2eApi`, `KeyStorage`, `OwnerSerializer`, `Sleeper`, `Clock`, `Telemetry`) | `fscp-client`, `fscp-crypto`, `flora-client`, `flora-client-api-contracts`, `flora-client-state`, `flora-client-fscp-state` |

**Активация крейтов (INV-11):** W0b — `flora-client-api-contracts`, `flora-client-request`, `flora-client-state`, `flora-client-fscp-state`, `fscp-client`/`fscp-crypto`/`fscp-core`, `flora-client-web` scaffold; `flora-client-bridge-contracts`/`flora-client-native`/`flora-client-ffi` — W9a; `flora-client-http` — W7a; `flora-client-chat` — W2d; `flora-client-fscp` — P3-1 (Stage 2A, transport-residual P2-F2). `flora-client-host` не создаётся. `fgt-wasm`/`fgui-wasm` — только по named consumer + ADR-03 trigger; `fscp-client-wasm` — not created in rev 21.2 (no named consumer; only via new ADR); `fscp-mobile-ffi` — current preview-only adapter for notification preview (no session/chat keys; retirement W9e; session/chat FFI — only `flora-client-ffi`); Desktop-крейты — не создаются.

**Request-building.** Сборка URL/заголовков/body/ошибок — в `flora-client-request`; `flora-client-web`, `flora-client-http`, `flora-client-ffi` реализуют только I/O (`Transport`). Parity-тест: одинаковый запрос из web/http/native даёт одинаковые method/path/headers/body. `flora-client` core использует тот же request-builder для auth/session/SSE. Read path: отдельный client-side cache beyond `ClientCacheSnapshot` не вводится; in-flight GET dedup — в адаптере; `ETag`/`If-None-Match` — только если публичный HTTP-контракт это поддерживает, иначе ADR.

**FSCP state.** `fscp-client` — чистая FSM: `FscpState` + `FscpInput { now, rng }` → `(FscpState, effects)`. `fscp-client` не делает I/O, не читает ambient clock/RNG, не зависит от `flora-client`/`flora-client-api-contracts`/`flora-client-state` и не владеет storage. Edge `fscp-client → fscp-crypto` — явный; crypto — pure computation с `&mut impl CryptoRng`. Persistence — только `flora-client-fscp-state` через `ClientStateEnvelope { kind: "fscp.session", revision }`; `flora-client` core не знает FSCP; `flora-client-chat` владеет только chat UX/cache, а `chat.cache` пишет через `flora-client-state` (`StateStore`); `flora-client-fscp-state` владеет только `fscp.*`. Ratchet/key backup state не покидает `FscpState`/envelope; plaintext-секреты в storage запрещены. `revision` монотонен per kind; lower/equal revision отклоняется. Тест: нет ребра `fscp-client → flora-client`; purity CI; state round-trip; ratchet restore; N/N−1 envelope; rollback/replay rejection.

**Web wasm-вход и сборки.** `flora-client-web` — wasm-bindgen-библиотека. Профили `core`, `fscp`, `chat` — ровно один на сборку; `fscp`/`chat` включают `core`; `compile_error!` на недопустимую комбинацию. Stage 2A: route group грузит один client-domain wasm-артефакт. Stage 2B: shell и messaging — разные `wasm-entry` route groups; `apps/<App>/wasm-entry` (shell) и messaging entry (`chat`) — отдельные `cdylib`. CI собирает `flora-client-web` во всех профилях, проверяет отсутствие FSCP-символов в `core`, размеры и экспорты. Domain wasm-bindgen exports — feature-gated; production `wasm-entry` exports only entry facade. TS-адаптер генерируется wasm-bindgen; ручной TS-фасад запрещён. `fscp-client-wasm` — not created in rev 21.2 (no named consumer); standalone supply only via new ADR; Web/Gov её не используют.

**Entry contract.** Production `wasm-entry` экспортирует только entry facade: `entry_abi_version`, `start`, `hydrate`, `on_sw_message`, `on_browser_event`. Domain API `flora-client-web` в production entry не экспортируется; generated bindings — для JS-клея и тестов. `apps/<App>/wasm-entry` владеет allowlist; CI падает на новый export вне allowlist. Mobile entry — native app + `flora-client-ffi`; правило web-entry на него не распространяется. JS glue вызывает только entry facade; domain-типы и секреты в JS не попадают.

**Feature composition (web).** Строки ниже — feature-состав артефакта, не deployment entries. Stage 2A: route family (feed/messages) собирает один client-domain артефакт. Stage 2B: shell и messaging — отдельные route groups; shell — `core` + Tier 1 non-chat features; messaging — `chat`. Tier 1 feature set фиксируется в W0a; economy/personhood/FRC не входят в Tier 1 без отдельного commitment. Новый deployment entry — ADR.

| Route family / feature bundle | Профиль артефакта | Features | Не входит |
| --- | --- | --- | --- |
| feed/profile/SEO | `core` | `flora-client`, `flora-client-request`, contracts | `fscp-client`, `flora-client-fscp-state`, `flora-client-chat` |
| messages/chat (Stage 2A, shadow/parity only) | `fscp` | `core` + `fscp-client` + `flora-client-fscp-state` | production chat surface; `flora-client-chat` до W2d |
| messages/chat (W2d) | `chat` | `core` + `fscp-client` + `flora-client-fscp-state` + `flora-client-chat` | тяжёлые ядра без строки ниже |
| economy route | `core`/`fscp` | feature `flora-economy-*` в том же артефакте | отдельный wasm-модуль без ADR |
| personhood route | `core`/`fscp` | feature `fpp-core` в том же артефакте | отдельный wasm-модуль без ADR |
| media/FRC route | `core`/`fscp` | feature `frc-i` в том же артефакте | отдельный wasm-модуль без ADR |

Mobile route group — native app module; wasm UI отсутствует. `flora-economy-wasm`/`fpp-core`/`frc-i-wasm` в web-профиле — библиотеки, линкуемые в `flora-client-web` feature; отдельными page-артефактами не становятся.

**Правило зависимостей.** `flora-client-request` — только `flora-client-api-contracts`; core — `flora-client-api-contracts` + `flora-client-request` + `flora-client-state`; `flora-client-state` — только внешние; `flora-client-fscp-state` — `flora-client-state` + `fscp-client`; `flora-client-chat` — `flora-client` + `fscp-client` + `flora-client-state` + `flora-client-fscp-state`; `flora-client-fscp` — `fscp-client` + `fscp-crypto` + `flora-client` + `flora-client-api-contracts` + `flora-client-state` + `flora-client-fscp-state`. FSCP — только у `flora-client-fscp-state`, `flora-client-fscp`, `flora-client-chat`, `fscp`-профиля `flora-client-web`, `flora-client-native` (facade composition для FFI, P7-1a) и `flora-client-ffi` feature `chat`; `fscp-client → fscp-crypto` — единственный FSCP-internal edge; `fscp-client` остаётся I/O-free. `flora-client-ffi` — native core + bridge DTO; `flora-client-http` — transport-only; `flora-client-web` — wasm, не `wasm-entry`. Core не содержит `cfg(target_arch)`-веток, кроме feature-флагов адаптеров. Traits: `Transport`, `Storage`, `SecureStore`, `Clock`, `Rng`, `Telemetry`, `Aead`, `Mac`. Один RNG-источник на платформу. Доменные ядра `economy`/`personhood`/`frc` — feature-gated в web-профиле; Mobile — feature-gated adapter modules в `flora-client-native` (`economy`/`personhood`/`frc`); base build без kernel deps; не в core.

**FFI ABI.** Canonical — [`ffi_abi.md`](documents/security/ffi_abi.md). Кратко: `ffi_abi_version`, `ffi_subscribe`/`ffi_unsubscribe`, `ffi_poll_events` (callback wake-only; `BufferTooSmall` + required length; FIFO per kind), `ffi_command`/`ffi_cancel`; `#[repr(C)]` envelope + UTF-8 JSON; payload ≤64 KiB; critical kinds не теряются (durable state + bounded backpressure; event may coalesce into `state.snapshot`), droppable — counters; `state.snapshot`/resync с `generation`; layout/null/overflow/alignment/panic tests; Rust 2024 `#[unsafe(no_mangle)]`, `unsafe extern "C"`, `unsafe_op_in_unsafe_fn = "deny"`; Kotlin/Swift не опрашивают состояние напрямую — только command/event. Payload benchmark (W9a): JSON 64 KiB на `mobile-ref`; binary payload — только если p95 не проходит бюджет, с той же generated-схемой.

### 8.2. FSCP SoT: момент переключения

- **W1a (крипто/canonical/wire):** Rust `fscp-crypto` + примитивы `fscp-core` — parity-target; `products/fscp/ts` остаётся SoT. Все изменения TS-крипто обязаны обновлять Rust-векторы. DoD: canonical JSON, Ed25519, X25519, RKE unwrap, franking-примитивы, differential transcript; ML-KEM/ML-DSA — feature `fcs2`, FCS-2 program, не parity; генераторы векторов остаются в TS до W2c1a.
- **W1b (клиентский FSM):** Rust `fscp-client` — parity-target по модулям. `products/fscp/ts` остаётся SoT до атомарного cutover. Parity matrix: `conversationSession`, `group`, `chatOrganizer`, `keyBackup`, `deviceRecovery`, `loginHandoff`, `unlockFlow`, `recoveryPhrase`, `syncOnLogin`, `frankingDisclosure`, `notificationPreview`; каждый модуль — vectors + property/negative tests. `unlockFlow` в FSCP — серверный unlock-complete; локальное — `webUnlock`. W1b стартует после W1a. **TS fallback scope:** после `W2c1a` новые сессии/вкладки используют Rust; TS fallback разрешён только уже открытым вкладкам до reload. Security-фикс идёт в Rust первым; TS backport — только FSM, не crypto; если backport невозможен, `fscp_fallback_disabled` (signed release/config) форсирует reload/feature-disable.
- **W2c1a (Stage 2A) / W2c1b (Stage 2B cleanup):** Code SoT крипто, canonical JSON, wire-примитивов и клиентского FSM переключается на Rust одним срезом `W1a+W1b+W2c1a`; production data path остаётся TS до `W2c2`. `W2c1a` — code SoT + shadow import `<origin>.shadow.v1` + TS fallback; production write/legacy wipe — `W2c2` после keyring/meta MAC + `FscpEpochCheck`. `W2c1b` — aggregate label (ADR-22); two-phase: **W2c1b-security** — Stage 2B cleanup после fallback-окна, удаление TS-крипто/FSM для non-chat маршрутов, не зависит от `W7b2a2`; **W2c1b-chat** — 30-day canary + удаление chat-профиля после `W7b2a2` (messaging origin + production web chat); mobile chat — W9c2. После `W2c1b-security` chat TS и `@flora/client-core` FSCP subpath используют wasm-backed `flora-client-web` `fscp` profile; прямые импорты `products/fscp/ts` запрещены (import-scan gate). Both feature-disable instead of kill-switch; W7c depends on `W2c1b-chat`. Security boundary: `W2c1a` — SoT/parity; полная XSS-граница — `W7b2a2`; Mobile native — OS sandbox/FFI.
- **Fallback window:** W0a фиксирует максимальное окно TS-fallback после `W2c2` и дату принудительного `W2c1b-security`; 30-day canary — минимум, не максимум. Превышение окна — feature-disable/release block; permanent dual-stack запрещён. **Security override:** security-фикс, который нельзя backport-ить в TS, немедленно отключает fallback (`fscp_fallback_disabled`), независимо от окна; это штатный fail-closed, не ADR-05 hotfix.
- **Stage 2A first consumer:** `/feed` (`core`) + `/login` (auth/session); `/messages` — production chat + messaging origin in `W7b2a2`; W2d — domain-only. TS-клиент замораживается до `W2c1b-security`.
- **Gate W2c1a (parity/SoT):** (1) все векторы и differential transcript; (2) property tests: нет повторного использования chain/message key и nonce, epoch/counter монотонны, replay/out-of-order отклоняются, decrypt идемпотентен, ratchet восстанавливается из storage; (3) группы: fan-out, ростер, self-copy, AAD-домены, лимит 128, удалённый участник; (4) key backup/device recovery: ревизии, rollback, locked epoch, `unlock-complete`, revoked device, login handoff, recovery phrase; (5) organizer: revision +1, 409, AAD; (6) franking/notification preview: векторы и негативы; (7) fuzz wire/canonical JSON/envelope/franking; (8) независимый security review композиции `fscp-client` + `fscp-crypto` + FFI, findings закрыты.
- **Gate W2c1b (canary + removal):** (9) `W2c1b-security`: non-chat TS removal after fallback window; (10) `W2c1b-chat`: 30-дневный Web-canary с метриками decrypt failures/security events и rollback-флагом после `W7b2a2`.
- **Differential:** transcript-тест (canonical JSON, Ed25519, RKE unwrap, ratchet step) на каждом релизе; wire v1 не меняется.
- **Security-фикс:** сначала Rust + новые векторы; после `W2c1b-security` TS-крипто нет, поэтому backport касается только TS FSM (если ещё жив); каждый backport требует вектора; TS-only крипто-фикс блокируется CI. Emergency (ADR-05): TS-hotfix разрешён при эксплуатируемой уязвимости или production-влиянии и Rust ETA > 48 ч; approval security owner + incident ticket; минимальный патч без wire-изменений; Rust-вектор/parity ≤ 5 рабочих дней; Rust-фикс ≤ 14 дней; CI-исключение timeboxed и tracked; post-incident review.

### 8.3. Клиентская безопасность и rollout

- **SEC-1, web (ADR-06).** `flora-client-web` хранит ключи как non-extractable `CryptoKey` + sealed profile в IndexedDB; KDF Argon2id — в Worker; имена DB/namespace изолированы для Social и Gov. Ключи не покидают WebCrypto/IDB; envelope sealing/unsealing — `Aead`-адаптер через WebCrypto; `flora-client-state` владеет форматом/AAD/rotation и не видит raw key bytes. Messaging origin — отдельный namespace/DB; plaintext/raw keys туда не переносятся, unlock независимый; encrypted key-backup/device-recovery envelope — по §9.2.2 п. 8. Web Locks — один писатель на профиль; без Web Locks — fail closed (read-only/reload). Threat model: XSS/CSRF/расширения браузера; CSP/COOP/COEP — §9.2. Auth-токены — только HttpOnly `__Host-` cookie; shell ставит bearer; wasm не хранит и не обновляет токены; `localStorage` для access/refresh запрещён; миграция очищает legacy-ключи; [`token_lifecycle.md`](documents/security/token_lifecycle.md). Media-cookie не выпускается; media — signed URL. CSRF — `__Host-flora_csrf` + `X-CSRF-Token` + `Origin`/`Sec-Fetch-Site`. Logout ставит `Clear-Site-Data: "cookies", "storage"`; тест проверяет очистку cookie/IDB.
- **Client state envelope.** Ratchet/session/key backup/chat cache — в `ClientStateEnvelope { version, kind, revision, key_id, aead, nonce, ciphertext }`; `kind` — namespaced `StateKind`; доменные крейты владеют kind-константами; `flora-client-state` проверяет формат/namespace. Ключи — KEK→DEK; KEK из Argon2id/OS keystore оборачивает DEK; `key_id` — DEK; DEK шифрует envelope; `ClientStateKeyMeta` хранит `kek_id`, `mac_key_id`, wrapped DEK и MAC. MAC-ключ профиля — non-extractable HMAC или HKDF от profile root key; `mac_key_id` в meta. DEK — один на `kind`; keyring per kind; `writes`/limit/state/rotation per kind; KEK общий; ротация KEK переупаковывает все DEK и re-MAC-ит meta всех kind; DEK rotation — только свой kind. **Web KEK rotation:** `wrapped_dek` — ciphertext; dedicated Worker выполняет transient `unwrapKey` DEK с `extractable: true` только на время rewrap, `wrapKey` под новый KEK, затем transient handle удаляется, а Worker завершается; «zeroize» для WebCrypto не заявляется (GC/handle не гарантируют стирание); активный DEK остаётся non-extractable; окно и residual risk фиксируются в `client_state_envelope.md` §5.2; при неприемлемом риске — re-encrypt envelope новым DEK. **Cross-kind ordering:** `fscp.*` persist-point фиксируется до `chat.cache`; `chat.cache` выводится из `fscp.*` и восстанавливается идемпотентно; crash между kind не оставляет organizer cache впереди ratchet; crash-between-kinds test — W2c2. AEAD — AES-GCM (WebCrypto, nonce 12) или XChaCha20-Poly1305 (RustCrypto native, nonce 24); выбор per platform в `aead`; nonce CSPRNG на запись, не переиспользуется; AAD — length-prefixed `version || kind || aead || revision || key_id || account_id || profile_id`; cross-account/profile swap отклоняются. Ротация — state machine; hard limit; atomic swap, N−1, crash recovery — `client_state_envelope.md`. `ClientStateKeyMeta` MAC; canonical meta включает `account_id`/`profile_id`; cross-account swap — fail closed; tamper — fail closed. `StateKind` registry — `tools/architecture.toml` + CI. Adding a kind: owner crate constant → registry → envelope kind + `MigrationRegistry` → keyring/meta → tests → CI. Auth-токены в envelope не хранятся; plaintext-секреты запрещены. `StateStore` + `MigrationRegistry`; неизвестная новая версия — fail closed без перезаписи; rollback читает N−1 schema. Write policy: persist-point на committed transition/message boundary; bounded coalescing; crash consistency через `revision`; per-kind rate limit. Rollback anchor: native — monotonic counter в OS keystore; web — residual risk; FSCP restore без server epoch/sequence check запрещён. Web storage eviction/quota: `navigator.storage.persist` где уместно; eviction трактуется как re-unlock + key-backup restore, не silent reset. Тесты: nonce uniqueness, rotation boundary/crash/two-tabs, rollback/replay rejection, restore old envelope+meta, cross-profile/account swap, key-meta tamper, wrapped-DEK tamper, **transient rotation handle dropped + Worker terminated; no zeroize claim**. `ClientCacheSnapshot` — field allowlist: ids, counts, timestamps, display names, route metadata; message bodies, attachment names, contact graph, tokens, keys, E2E-plaintext запрещены.
- **Legacy state migration.** `W2c1a` shadow-импортирует ratchet/session/key-backup metadata в `<origin>.shadow.v1`; `W2c2` — hardening/keyring/rotation; нечитаемый `kind` — re-unlock + key-backup restore; молчаливый reset запрещён. Нормативная карта — `documents/security/legacy_state_migration.md`; создаётся до `W2c1a` и входит в W0a record. Exit: round-trip, rollback N−1, two-tabs, crash, cross-account/profile swap reject, legacy cleanup; миграция one-time/idempotent. Production write gate: envelope write и wipe legacy — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; до этого — shadow. Fallback: flag-rollback на TS после первого production envelope-write запрещён; rollback = re-unlock + key-backup restore. **Production envelope-write gate:** verified end-to-end restore drill (fresh key-backup + session/chat cache recovery) и documented read-only export/downgrade path; если downgrade не поддерживается — signed data-loss acceptance (security + product) с user messaging. Без этого W2c2 production write не включается.
- **Backup cadence/RPO.** W0a фиксирует key-backup cadence и RPO; last-backup timestamp показывается в UI; restore drill покрывает stale/offline backup; профиль без свежего backup — alert; production envelope write не включается без RPO-решения.
- **FSCP session restore check.** Web restore использует server epoch/sequence check endpoint (server DTO — `flora-messaging-contracts`; generated copy — `flora-client-api-contracts`; server validation — `fscp-core` over primitives; `flora-messaging` maps DTO; epoch store — `flora-messaging`; route: client → shell `/api/fscp/epoch-check` → `flora-api` internal). Без endpoint — re-unlock + key-backup restore; тест mismatch/re-unlock — W2c2. Mobile native — OS monotonic anchor + server check; re-unlock + key-backup restore при mismatch; restore drill обязан покрывать stale/offline backup (RPO).
- **Logout/account switch.** Shell отправляет `bridge:lock`/`bridge:logout` в messaging origin при logout/смене аккаунта; messaging origin очищает/блокирует keys/state, отклоняет bridge token с чужим `account_id`/`session_id`. Bridge token привязан к `session_id`/epoch; shell отзывает при logout; lock/logout требуют ack + retry; messaging origin locks on 401/renew failure. Mobile native — Rust core wipe + OS keystore clear; UI не сохраняет секреты. `Clear-Site-Data` на shell дополняется bridge-lock, не заменяется. Тест: украденный refresh после logout → 401; закрытый shell/crash → keys locked; после logout старые plaintext/keys недоступны.
- **Access token after logout (residual).** Logout отзывает refresh family, bridge lock и `Clear-Site-Data`; access token живёт до `exp` (≤15 min); server-side session store не вводится. High-risk actions — re-auth/revocation check; owner — security owner.
- **Web unlock (локальный).** `Locked → Unlocking (Argon2id в Worker) → Unlocked (non-extractable CryptoKey + session key в памяти) → Locked` по reload/idle/logout/ratchet reset. Passphrase не хранится; Argon2id-параметры фиксируются/версионируются; минимум — ≥19 MiB, t ≥2, p ≥1 с калибровкой 250–500 ms; ниже — fail closed. Это не FSCP `unlockFlow` (серверный unlock-complete). Stage 1 не вводит Rust `webUnlock`; TS-unlock остаётся с residual risk и заменяется в Stage 2A вместе с FSCP-cutover.
- **XSS residual risk и origin isolation.** Non-extractable `CryptoKey` не мешает same-origin XSS использовать ключ и читать plaintext; wasm linear memory — память страницы. Митигация — CSP, Trusted Types, `frame-ancestors`, запрет сторонних скриптов. Isolation hard gate: маршрут, который держит E2E plaintext или ключи, обязан жить на изолированном origin (ADR-10); plaintext/raw keys не переносятся через bridge — messaging origin делает независимый unlock; encrypted key-backup/device-recovery envelope — по §9.2.2 п. 8. Для production chat (W7b2a2) изоляция обязательна; waiver не допускается.
- **Mobile security (native).** OS keystore/secure enclave; app sandbox; no WebView for user content; deep link/intent validation; markdown allowlist-sanitizer для user content; FFI payload validation; no secrets in UI; wipe on logout/account switch; screenshot protection — по продукту; certificate pinning — по продукту; biometric unlock — optional. Mobile UI не логирует токены/ключи/plaintext; crash reports redacted. `flora-client-ffi` — единственный путь UI → core; прямой HTTP с токенами из UI запрещён; [`token_lifecycle.md`](documents/security/token_lifecycle.md), [`ffi_abi.md`](documents/security/ffi_abi.md).
- **Auth adversarial suite.** Gate `W2b1` exit: cookie tossing, session fixation, CSRF bypass, CSRF rotation on login, open redirect, token replay, cross-tab refresh rotation; CI. Повторный parity-прогон — перед Stage 2B.
- **Refresh rotation.** Shell выдаёт refresh в `__Host-flora_refresh` с rotation: каждый успешный refresh инвалидирует предыдущий (token family); повторное использование — отзыв family + security event; cross-tab — Web Locks. Shell — единственный refresh owner на web; `flora-client-web` refresh не выполняет; native — `flora-client` core. Network-retry race: идемпотентный replay привязан к `jti` использованного refresh-токена + server `retry_nonce`; grace ≤30 s; stolen token + новый `request_id` — reuse detection.
- **Storage cleanup assertion.** После login `localStorage`/`sessionStorage`/IndexedDB не содержат legacy-ключей; runtime assertion + CI-тест.
- **SSR output encoding.** Rust view-layer/`flora-ui` выводят user content только как escaped text/attributes; raw HTML/`innerHTML` запрещён; markdown — allowlist-sanitizer; XSS payloads — G1/G2. `ClientCacheSnapshot` экранируется; Trusted Types-тест покрывает JSON-блок.
- **CSP lint.** CI падает на `unsafe-inline`/`unsafe-eval` вне `'wasm-unsafe-eval'`; baseline — §9.2.1.
- **Supply chain.** `cargo deny` + `cargo vet`/`cargo audit`; `npm audit` для JS-клея **и отдельно для `apps/web`/`apps/gov`** (root workspaces их не покрывают); pinned `wasm-opt`/`rustc`; SLSA provenance; SRI для загрузчика; signed hash-manifest. Версии не «latest».
- **Island trust boundary (future Desktop).** Desktop FGCE-поверхность не получает ключи/токены/plaintext; future ADR.
- **SEC-1, native.** OS keystore/MMKV + шифрование файла; один писатель на профиль; явное обнуление после logout/ratchet.
- **SEC-1, server.** SSR не хранит клиентские ключи; `flora-client-http` работает с shell-owned session/Bearer и публичными DTO; `ClientCacheSnapshot` не содержит ключей/токенов.
- **Wasm key lifetime:** ключи в zeroize-обёртках; после logout/ratchet — явное обнуление; memory growth не защита.
- **Web CSP.** Canonical — [`csp.md`](documents/security/csp.md): `default-src 'self'`; `script-src 'self' 'wasm-unsafe-eval'`; `style-src 'self'` + per-response nonce/hash; `style-src-attr 'none'`; `img-src 'self' blob: https://media.<domain>`; `media-src 'self' https://media.<domain>`; `connect-src 'self'`; `worker-src 'self'`; `form-action 'self'`; `frame-src 'none'`; `frame-ancestors 'none'`; `base-uri 'none'`; `object-src 'none'`; `manifest-src 'self'`; `require-trusted-types-for 'script'`; `report-to flora-csp`; `data:` для user content запрещён; MIME allow-list — SSR/renderer. COOP/COEP/CORP/Permissions-Policy/Referrer-Policy — `csp.md` §3.
- **Hardening:** Trusted Types, dependency pinning/audit для crypto/markdown/html, security events, запрет plaintext preview в push, markdown/html threat review, `html-to-image` CSP-тест + pin/SRI, HSTS/Permissions-Policy/Referrer-Policy/frame-ancestors, `Cache-Control: private, no-store` + `Vary: Cookie` для auth SSR, `X-Content-Type-Options: nosniff`, лимиты декодеров, redaction логов shell.
- **KDF fallback:** main-thread fallback с telemetry при сбое Worker; zeroize; лимит времени; без passphrase/ключей в логах; key storage/backup — fail closed; CSP-тест.
- **Mixed versions:** старые TS-клиенты и новые Rust-клиенты сосуществуют; `flora-api` version negotiation, feature flags, запрет wire-изменений во время миграции. Mobile native — version handshake `bridge_abi_version`/`ui_build_id`.
- **Wasm provenance.** Hash-pin защищает от подмены артефакта, не от XSS в загрузчике. Сборка wasm — reproducible (pinned rustc/wasm-opt, no timestamps); manifest хэшей checked-in + CI; release provenance/SLSA; loader и wasm версионируются вместе; SW не отдаёт несовместимую пару.
- **Browser matrix:** Chromium/Firefox/WebKit (desktop + mobile) в Playwright; Safari — отдельный smoke. Per-browser CSP/TT/COEP status (`enforced`/`fallback`/`residual`) — [`csp.md`](documents/security/csp.md); если браузер игнорирует директиву, гейт не пройден.
- **Zeroize-аудит, redaction-тест логов, единственный RNG** — DoD Stage 2A.
- **Mobile device matrix:** low-end Android, mid-range Android, iPhone mid; cold start/INP/memory/crash-free; VoiceOver/TalkBack; IME/RTL/zoom; store review.

`flora-client-api-contracts`, `flora-client-request`, `flora-client-state`, `flora-client-fscp-state` — новые нейтральные крейты вне Social. Их рёбра — §2.3 `architecture.md` и `validate_architecture_rust.ps1` как per-crate adjacency; W0b добавляет рабочие крейты.

### 8.4. Крипто-стек FCS-2

**Статус:** [`ADR-21`](documents/adr/adr_21_crypto_suite_pq_migration.md) (`accepted` 2026-11-11) + [`ADR-26`](documents/adr/adr_26_fcs2_only_cutover.md) (`accepted` 2026-11-26). FCS-2 — единственный suite; FCS-1 retired, v1 write/read удаляются атомарно на `FCS2-G2`. Нормативная спека — [`fscp_v2.md`](documents/security/fscp_v2.md); v1 archive — [`fscp_v1_historical.md`](documents/security/fscp_v1_historical.md). MLS/key transparency/PQ ratchet — v2.1.

| Область | `FCS-1` (v1, current) | `FCS-2` (v2, target) |
| --- | --- | --- |
| AEAD сообщений/RKE | `XChaCha20-Poly1305` | без изменений |
| Key agreement | `X25519` | `X25519 + ML-KEM-768` |
| Подпись envelope | `Ed25519` | `Ed25519 + ML-DSA-65` |
| Hash wire | `SHA-256` | `SHA-256`; safety number — `SHA-512` |
| Hash внутренний | `SHA-256`/`BLAKE2b` | `BLAKE3` для Merkle/key transparency; wire transcript — `SHA-256` |
| Password/recovery KDF | `Argon2id` | без изменений |
| Recovery phrase | 12 слов | 24 слова / 256 бит; v1 читается |
| Media | `AES-GCM` | `XChaCha20-Poly1305` STREAM |
| Локальный storage native | `XChaCha20-Poly1305` | без изменений |
| Локальный storage web | `AES-256-GCM` (WebCrypto) | без изменений; единственное at-rest исключение |
| Группы | per-recipient RKE | sender keys (малые) / MLS (большие) + hybrid KEM |
| Random | OS CSPRNG | без изменений |

**Правила.** Гибрид обязателен: чистый PQ/классика в v2 не допускаются. v2 envelope несёт `cryptoSuite`/`kemId`/`sigId`/`aeadId`/`hashId`; неизвестный suite — fail closed; downgrade запрещён; v1-история read-only. `AES-256-GCM` — только web `ClientStateEnvelope`; wire/media/backup v2 — `XChaCha20-Poly1305`; legacy v1 media `AES-GCM` read-only. Групповой per-recipient ML-KEM запрещён как default; до PQ группы — sender keys/MLS. `FCS-2C` — опциональный консервативный suite после аудита.

**Web.** WebCrypto не предоставляет ML-KEM/ML-DSA; PQ-часть идёт через wasm, учитывается в бюджете и constant-time требованиях.

**Гейты.** FIPS 203/204 KAT, гибридные transcript-векторы, негативы implicit rejection/downgrade/подмены компоненты, differential TS/Rust, внешний аудит комбинера/ratchet/key backup/recovery, canary decrypt-failure. Детали — ADR-21 §6.

---

## 9. Сервер — что меняется и что нет

Не меняется: публичные routes, DTO и публичный HTTP-контракт `flora-api` (эволюция — additive-only + deprecation window + min supported client version); служебные маршруты добавляются как internal, напрямую в браузер не публикуются: media sign, bridge control-plane, FSCP epoch-check (браузер — только через shell `/api/fscp/epoch-check`); **native `POST /media/sign` + `POST /fscp/epoch-check` — additive native-only public routes**; модули Social, `*-contracts`, `flora-migrate`, правила §2.3. Меняется auth-middleware: **browser-facing `flora-api` — Bearer-only после W7a и изолирован от browser-пути**; до W7a cookie-fallback `optional_bearer_jwt` разрешён только на shell-facing listener и при browser-path isolation; native/public listener отвергает cookies. Browser-path isolation — separate hostname/port, no cookie/CORS; ingress allow-list — shell only; native (mobile/desktop) — публичный DPoP-bound Bearer endpoint (ES256 per-device key) с rate-limit/abuse controls; app attestation — optional issuance-time check; W0a gate before W9c1 production; W9c1 non-production until closed; W9c2 blocked until closed. Stage 2B завершает удаление legacy: bare cookies принимаются один релиз, затем 401.

**Listener/route partition.** `flora-api` имеет два listener-а: (1) **shell-facing** — public API для браузера через shell, включая `/auth/*`, + internal routes (media sign, bridge control-plane, FSCP epoch-check для web shell); no cookie/CORS; ingress allow-list — shell only; (2) **native public** — public API + `/auth/*` + `POST /media/sign` + `POST /fscp/epoch-check` для mobile/desktop; Bearer only; rate-limit/abuse controls; internal routes (media byte, bridge control-plane) отсутствуют. Auth endpoints — на обоих listener-ах; deployment probe покрывает оба; code-level partition — два Router/middleware stack с отдельными state, не только deployment probe. `/_internal/upstream/*` — shell-only loopback/private, не `flora-api`. Внутренний route на native listener — 404/403; probe: cookie auth → 401, foreign Origin → no CORS, non-shell source → 403.

### 9.1. Серверное ядро

```mermaid
flowchart TB
    Browser["browser"] --> Nginx["nginx"]
    Nginx --> Shell["Next.js BFF-lite (Stage 1/2A); Rust shell (Stage 2B)"]
    Native["Mobile native / future Desktop"] -.-> Api["flora-api: middleware, routes, gateway"]
    Shell --> Api
    Api --> Social["flora-social: composition"]
    Social --> Auth["auth"]
    Social --> Users["users"]
    Social --> Content["content"]
    Social --> Messaging["messaging"]
    Social --> Organizer["chat-organizer"]
    Social --> Music["music"]
    Social --> Notif["notifications"]
    Social --> Verify["verification"]
    Auth --> Db[("PostgreSQL flora_core")]
    Users --> Db
    Content --> Db
    Messaging --> Db
    Organizer --> Db
    Music --> Db
    Notif --> Db
    Verify --> Db
    Social -. "in-process" .-> Peers["FIRA / FSA / FEP / FGP / FPP / FRC"]
    Social -. "validator" .-> FSCP["FSCP core"]
```

Браузерный трафик — только через shell; mobile native — напрямую в `flora-api` с bearer. `flora-api` не принимает browser cookie-auth в обход shell.

Правила: хост и продукт-композиция не содержат бизнес-логики; модуль владеет только своими таблицами; чужие данные — через `*-contracts`; functional-ядра остаются embeddable; вынос модуля в сервис — через контракт/gRPC/события, не общую БД; миграции — только `flora-migrate`.

Меняется: судьба gRPC/protos — решение W0a (архив или контракты будущего выноса); клиентские крейты (`fscp-client` — в FSCP, `flora-client*` — в Flora.Client) — часть общего workspace; веб-шелл — Stage 1/2A Next.js BFF-lite, Stage 2B Rust shell (`apps/_shared/server` — HTTP/SSR pipeline + `ShellPolicy`; thin per-app binaries `apps/social_web/server`/`apps/gov_web/server`, создаются W7a1; current: Next.js front-door `apps/web`/`apps/gov`); `flora-api` — единственная точка входа доменного API; browser — через shell, mobile — напрямую; shell — узкий control-plane API.

### 9.2. Веб-шелл: ответственность и поток

```mermaid
flowchart LR
    Browser["браузер: DOM + Leptos + client wasm"] --> Nginx["nginx"]
    Nginx --> Shell["Next.js BFF-lite (Stage 1/2A); Rust shell (Stage 2B)"]
    Shell --> Api["flora-api"]
    Api --> Social["flora-social + modules"]
```

Шелл — отдельный deployable, не модуль и не точка бизнес-логики:

- **Stage 1/2A:** Next.js BFF-lite; SSR view-layer — TS/React; статика, sitemap, SEO, image/font optimization — Next.js; dehydrated `ClientCacheSnapshot` в HTML (bytes-бюджет — `budgets.md`; field allowlist — §8.3; TTL + cap entries). Snapshot — default для authenticated routes; opt-out только решением W0a с измеренным TTFB/LCP бюджетом; public/SEO — streaming без snapshot; молчаливый no-cache default запрещён.
- **Stage 2B:** Rust shell на `apps/_shared/server` + thin `apps/<App>/server` binary; static/sitemap/robots/image/font optimization переходят к `apps/_shared/server`/nginx/static service по решению W7a; W7c/W8 — parity-тест. Детали — `stage2b_rust_ui.md`.
- **SSR data-loading.** Authenticated routes — buffered SSR: данные до рендера; `ClientCacheSnapshot` — после данных и до hydration. Public/SEO — streaming opt-in; snapshot не эмитится. Error boundary на маршрут; ошибка ресурса → client fetch fallback. Режим фиксируется в W7a; изменение — через бюджет/ADR; TTFB/LCP — G1.
- **Progressive enhancement.** Gov/public рендерят контент и отправляют формы без wasm; wasm — enhancement. Auth app routes могут требовать wasm после первого paint; при провале загрузки shell отдаёт читаемую ошибку и retry, не пустой экран. No-JS — G1/G2/W8.
- **No-JS form contract (Gov/public).** SSR-форма — `<form method="post" action="...">`; CSRF — hidden **form-scoped single-use** token (не session `__Host-flora_csrf`); shell/server валидирует и отвечает `303 See Other` или re-render с ошибками (422); клиентская валидация/optimistic UI — wasm enhancement. State-changing GET запрещены; поиск — GET с идемпотентной семантикой. Anonymous Gov/public: hidden field — из signed `RenderContext` (`form_token`); binding — `session_id=none`/`account_id=none` + route/form/origin/exp; `form_token` TTL — 30 min default / 60 min Gov long-form (не 60 s; `RenderContext` остаётся ≤60 s); idempotency/in-flight/expiry — §9.2 BFF-lite.
- **Single auth edge (INV-18).** Production per app origin: Next.js front-door (Stage 1/2A) или Rust shell front-door (Stage 2B); Social, Gov и messaging — отдельные origins/trust boundaries; messaging не является вторым auth edge (bridge token from shell only). Вторая поверхность в том же origin — shadow-only или render upstream без cookies/CSP/CSRF; production dual-run auth запрещён. `ShellPolicy` — единственный источник cookie/CSRF/CSP/SSE для активного shell.
- **Cutover topology.** Rust shell — front-door с W7a1; Next.js — read-only upstream renderer для немигрированных маршрутов. Canonical — [`web_upstream_trust.md`](documents/security/web_upstream_trust.md). Shell снимает cookies, подписывает read-only `UpstreamContext` (`aud=web-upstream`, TTL ≤30 s, user/session/roles + route scope, без токенов) и проксирует только `GET`/`HEAD`/`OPTIONS` data calls через `/_internal/upstream/*` (callback selected; hop/TTFB — `budgets.md`; прямой `Next.js → flora-api` запрещён). Endpoint не маршрутизируется извне (loopback/private), отвергает browser cookies/Origin и path вне route scope. `UpstreamContext` подписывается shell-ключом (rotatable, не media/`flora-api` key); Next.js проверяет подпись/aud/exp. KMS-backed key ring; `kid`; active/retiring; overlap ≥ TTL + 60 s + clock skew; TTL ±60 s; один key ring; revoke; private key не покидает KMS/shell. Next.js public-key source — shell `/_internal/keys/upstream` (loopback/mTLS) или KMS; cache ≤60 s; unknown `kid` → refetch; revoked `kid` → reject. Render path — `RenderContext { form_token, route_scope, request_id }` (`X-Flora-Render-Context`, TTL ≤60 s); `form_token` — standalone signed token (`aud=web-form`), single-use, route/form-scoped; TTL независим от `RenderContext`; session CSRF не передаётся. Auth endpoints (`/auth/*`, login/logout/refresh) — shell-owned с W7a1; Next.js form posts to shell; CSRF hidden field — form-scoped token; session CSRF стабилен в shell. Next.js не ставит cookies/CSP/CSRF и не ходит в `flora-api` напрямую. Shell strip-ит inbound `X-Flora-*`/`Authorization`/cookies. W7a immediate rollback (cutover window) — previous Next.js front-door + cookie/CSRF fixture; stop/go metrics; rollback ≤5 min. After W7a production closure / W7c, rollback to Next.js as auth edge запрещён — use kill switch. After W7c — only committed route list (Tier 1 + chat); W2d — domain-only; production chat — W7b2a2. Upstream render trust: Next.js — trusted for content markup, untrusted for executable content; shell применяет allowlist-rewriter и strips/rejects `<script>`/inline handlers, `meta[http-equiv=refresh]`, external `link[rel=preload/prefetch]`, inline styles/handlers; strip `Set-Cookie`/`CSP`/`Location` upstream или validate redirect allowlist; external links — `rel=noreferrer`; enforces CSP; forms/links allowed; compromise Next.js = auth-edge incident; incident response/SLA; rewriter p95 CPU/alloc — `budgets.md`; W7a/G1 — compromised-upstream test (meta-refresh, redirect, Set-Cookie, mXSS). Proxy path allowlist: shell проксирует только явные public paths; internal routes deny; probe. Upstream data plane cache: `/_internal/upstream/*` responses — `Cache-Control: private, no-store` + `Vary: Cookie`; Next.js route/segment cache disabled for authenticated upstream; cross-user cache isolation test — W7a/G1. **Upstream kill switch:** per-route `upstream_enabled=false` + global disable; shell serves 503/maintenance for affected residual routes, committed Rust routes stay; after W7a production closure / W7c never roll back to Next.js as auth edge; revoke upstream key ring/rotate signing key on incident. **Rewriter fail mode:** malformed/unsupported upstream HTML or rewriter error → fail closed (503/maintenance); raw pass-through запрещён.
- **Residual topology (post-W7c).** Rust shell — единственная browser auth edge **на каждом app origin**; Next.js, если остаётся для Tier 3, — read-only upstream renderer за shell; вне 0-TS DoD; `W7b2a1` — Tier 1 + Tier 2 non-chat ([ADR-29](documents/adr/adr_29_client_end_state.md)). Residual требует signed acceptance (security + web + product) и compromised-upstream test. Residual TTFB/LCP budget includes two shell traversals (data + HTML); numbers — `budgets.md`.
- **Shell control-plane contract.** `artifacts/contracts/shell/*.schema.json` — SoT для auth/bridge/CSP-report/health/SSE-envelope + `UpstreamContext` + `RenderContext`; Rust/TS-типы генерируются, checked-in; `apps/_shared/server/schema` — generated; CI `shell-contract` перегенерирует и падает на diff. Bridge ticket/token, `aud=messaging`, route allow-list, TTL и коды ошибок — часть схемы; `/api/fscp/epoch-check` — proxy route (auth/CSRF/rate-limit). Auth-rate-limit — `flora-auth`; shell добавляет rate-limit для bridge endpoint и CSP-report (429 + security metric). Internal routes (`/_internal/upstream/*`, media sign, bridge control-plane, epoch-check proxy) требуют service authentication (short-lived service JWT: EdDSA, KMS `kid` ring, `aud=flora-api-internal`, TTL ≤5 min, rotation/revocation/overlap); ingress allow-list — второй слой, не единственный; probe non-shell → 403/404.
- **Cookie/session-контракт.** Production-имена `__Host-flora_refresh` (7 d), `__Host-flora_access` (15 min), `__Host-flora_csrf` (double-submit, читается wasm). `__Host-flora_media_access` не выпускается; media — signed URL от media-owning module через internal route `flora-api` по запросу shell/auth; signing key — в KMS media-модуля; shell ключ не хранит. HttpOnly (кроме CSRF), Secure, Path=/, Priority=High, без Domain; `__Host-flora_csrf` — SameSite=Strict, non-HttpOnly. Target: access `Lax`, refresh `Strict`, CSRF stable per session; delta-таблица — `status-matrix`. Auth-токены — только shell/native core; wasm/UI их не видят; [`token_lifecycle.md`](documents/security/token_lifecycle.md). Legacy bare cookies — один релиз, затем 401; Stage 2B parity: legacy bare cookie → 401, Bearer → 200, mixed → 401.
- **`bff-contract` (INV-24).** Один host-neutral schema/state machine для cookie names/flags/TTL, CSRF, proactive refresh, 401 replay, SSE lifetime, logout/legacy cleanup; SoT — `artifacts/contracts/bff`; implementations — Next.js Stage 1/2A и Rust shell Stage 2B; CI `bff-contract` прогоняет одни fixtures против обеих. Next.js upstream в Stage 2B не bff-реализация. `ShellPolicy` — параметризация, не второй контракт.
- **BFF-lite.** Shell читает `__Host-flora_access`, ставит `Authorization: Bearer` в `flora-api` для REST, media и SSE; proactive refresh перед любым запросом, включая POST/PATCH/DELETE, если TTL ниже порога (W0a фиксирует значение; ориентир 20–30% или 2–3 min); upstream 401 после мутации не replay-ится; No-JS POST получает refresh до forwarding; refresh fail → 401/303 на login. CSRF стабилен на сессию и не ротируется с access. Shell — единственный refresh owner на web; `flora-client-web` refresh не выполняет. `auth_refresh_replays` защищает refresh, не прикладную операцию; повтор мутации — только с `Idempotency-Key`. Refresh rotation/reuse detection; token family — `flora-auth`; shell stateless; cross-tab — Web Locks + jitter; network-retry idempotency — `jti` + server `retry_nonce`, grace ≤30 s. Server-side session store не вводится. **ReplayStore:** shell-owned Redis-backed TTL registry for `bridge_ticket`/`form_token` + form idempotency records (`SET NX PX`, key hash, fail closed); in-memory — dev/single-node only; it is not a server-side session store. **Form token:** TTL 30 min (60 Gov long-form), bound to session/route/form/account/origin; anonymous — `session_id=none`/`account_id=none`; single-use; consumed-token marker TTL = token TTL; replay within 10 min returns cached result; idempotency record — `submission_id` + status + response digest + redirect target (`Location`, только для 303), без response body, TTL = 10 min replay window; in-flight duplicate — 409 + `Retry-After`; completed duplicate — replay status + `Location` (303), body не воспроизводится; after idempotency window — 403/409; clock skew ±60 s; expiry re-renders form with new token; `form_token` hash — `Idempotency-Key`.
- **CSRF.** Session `__Host-flora_csrf` + `X-CSRF-Token` (wasm same-origin fetch); no-JS forms используют form-scoped single-use token из `RenderContext`; shell проверяет токен, `Origin`, `Sec-Fetch-Site` на мутациях; state-changing GET запрещены. Тест: перечень state-changing GET пуст; `Origin`/`Sec-Fetch-Site` проверяются на каждой мутации; form token completed replay within 10 min → cached result/303; in-flight → 409 + `Retry-After`; after idempotency window → 403/409; expiry → re-render; anonymous Gov long-form double submit на 1/11/59-й минуте.
- **CSP/COOP/COEP.** `COOP: same-origin` — shell top-level; messaging iframe `credentialless` требует `COEP: credentialless` (или `require-corp` + `CORP`); separate-window bridge — `same-origin-allow-popups`; CSP-report endpoint rate-limited/no-store.
- **SSE.** Shell проксирует поток; upstream heartbeat — 25 с, `proxy_read_timeout` ≥60 с; соединение живёт ≤ min(access-cookie TTL, `Jwt:AccessTokenMinutes`, 60 min); затем shell закрывает, клиент переподключается и проходит refresh; **reconnect overhead p95 — budget; W7a выбирает mid-stream renewal или SSE-scoped token; forced reconnect только на auth failure**; Next.js/Rust shell — sticky per user; per-user/per-IP caps — `budgets.md`, при превышении — 429/закрытие oldest + security metric; production >1 shell instance requires Redis pub/sub; reconnect replay — Redis-backed window или explicit `resync` budget; single instance — dev/single-node с записанным риском. Кадр несёт `id: <cursor>`; hub — per-user ring buffer с cap events/bytes + retention; реконнект с `Last-Event-ID` — replay из окна, иначе `event: resync` + REST sync и новая подписка; resync/replay budgets — `budgets.md`; backoff с jitter. Signals — инвалидационные подсказки, exactly-once не требуется. nginx: `proxy_buffering off`, `proxy_cache off`, `X-Accel-Buffering: no`.
- **Media.** User content — только отдельный media-origin, short-lived signed URL (`signed_urls.md`); media-owning module подписывает URL через internal route `flora-api` по запросу shell; shell использует batch sign для list/feed, чтобы избежать N+1; media-origin проверяет `kid`/`exp`/`scope`/`sig`/`uid`, не читает cookies. Sign-запрос несёт requester identity/claims; media-owning module проверяет requester→media_id access до подписи; `uid` — claim о владельце, не authorization. Media-byte route — internal/media-origin-only или object storage с приватным доступом; на native public listener его нет. Signing: Ed25519 + `kid` ring primary; key ownership — media-owning module/KMS; `flora-api` — route only; HMAC — fallback only if media origin cannot verify Ed25519; ring overlap ≥ TTL + clock skew, revoke/rotate on incident. TTL — `signed_urls.md`; query string redacted из access logs/analytics. Pass-through Range/If-None-Match/If-Range; 206/Content-Range/Accept-Ranges/ETag; streaming без полной буферизации; лимиты; `Cache-Control: private, max-age` — `signed_urls.md`, без `Vary: Cookie`. MIME allow-list; inline — только image/video/audio; attachment — остальное; inline SVG/HTML запрещён; nosniff; Referrer-Policy: no-referrer; CORP/CORS при COEP. Shell CSP разрешает media-origin в `img-src`/`media-src`/`connect-src`. Native media — `POST /media/sign` (Bearer, rate-limit, requester→media_id access, `media-signing-contracts`) → signed URL; media origin cookie-free; media-byte internal. Expiry UX: `<img>`/`<video>` refresh-on-403 через shell (явный, не silent); no-JS — public scope/короткая страница; поведение фиксируется в W7b2a2.
- **Forwarded headers.** nginx перезаписывает `X-Forwarded-For: $remote_addr`; shell доверяет XFF только от localhost/configured CIDR; client-supplied XFF игнорируется; `X-Flora-Client: web/{version}` — advisory. Тесты: spoof XFF, rate-limit/version gate.
- **Proxy hardening.** Strip hop-by-hop, reject `Content-Length` + `Transfer-Encoding`, max body, read/upstream timeouts, upstream TLS verify, header allowlist.
- **Shell policy.** `apps/_shared/server` параметризуется `ShellPolicy` (CSP, cookie names, route table, upstream) для Web/Gov; форк библиотеки запрещён.
- **Health/obs.** Health/readiness, structured logs, `traceparent` shell → `flora-api`, метрики TTFB/5xx/SSE. SLO/alerting обязательны для auth/refresh reuse, bridge ticket replay, decrypt failures, media 403 spikes, non-shell probe; thresholds/retention — W7a/G1. Shell не ходит в БД и не импортирует модули Social; только `flora-api` по HTTP.

#### 9.2.1. CSP и origin-матрица

**Canonical:** [`csp.md`](documents/security/csp.md). Ниже — сводка; при расхождении побеждает `csp.md`.

| Топология | `script-src` | `connect-src` | `img-src` | `media-src` | `frame-src` | `frame-ancestors` | Примечание |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Shell same-origin | `'self' 'wasm-unsafe-eval'` | `'self'` | `'self' blob:` | `'self'` | `'none'` | `'none'` | базовая; `data:` для user content запрещён |
| Shell + sandboxed messaging iframe | `'self' 'wasm-unsafe-eval'` | `'self'` | `'self' blob: https://media.<domain>` | `'self' https://media.<domain>` | `https://messaging.<domain>` | `'none'` | iframe `credentialless`; shell COEP `credentialless` |
| Messaging origin | `'self' 'wasm-unsafe-eval'` | `'self' https://shell.<domain>` | `'self' blob: https://media.<domain>` | `'self' https://media.<domain>` | `'none'` | `https://shell.<domain>` | без refresh-cookie |
| Media origin | `'none'` | `'none'` | `'none'` | `'none'` | `'none'` | `'none'` | signed URL, inline allow-list, `nosniff`, `CORP`, `Referrer-Policy: no-referrer`; без cookies |

Базовая строка «Shell same-origin» — только для страниц без user content; для страниц с user content — строка с `https://media.<domain>`.

Базовые директивы shell: `default-src 'self'`, `style-src 'self'` + per-response nonce/hash; `style-src-attr 'none'`; inline `style` attributes запрещены; прямые property-присваивания (`style.color = …`) и `setAttribute('style')` запрещены; dynamic values — только `flora-ui::style_props` (`style.setProperty('--flora-*', …)`); `'unsafe-inline'` запрещён. Если framework требует inline `style` — framework spike fail; исключение только `'unsafe-hashes'` + явные hashes + ADR. `img-src 'self' blob:`, `worker-src 'self'`, `form-action 'self'`, `base-uri 'none'`, `object-src 'none'`, `manifest-src 'self'`, `require-trusted-types-for 'script'`, `report-to flora-csp`. `frame-src 'none'`, `connect-src 'self'`, `img-src 'self' blob:` и `media-src 'self'` — только same-origin shell; при messaging iframe/origin и media origin — строка матрицы. `data:` в `img-src` для user content запрещён; MIME allow-list — SSR/renderer. **Cacheable public/SEO pages:** hash-based `style-src`; auth pages — per-response nonce; смешивать в одном ответе запрещено. COEP включает `CORP`/CORS для media; тест — на каждой топологии. `COOP: same-origin` — shell top-level; `credentialless` iframe требует `COEP: credentialless` (или `require-corp` + `CORP`); separate-window bridge — `same-origin-allow-popups`; одна топология на браузер. Значения: `COOP: same-origin` (или `same-origin-allow-popups`); `COEP: credentialless`, `require-corp` — при SharedArrayBuffer; `Referrer-Policy: strict-origin-when-cross-origin`; origin bridge — `no-referrer`; `Permissions-Policy` — явный allow-list; `X-Content-Type-Options: nosniff`. CSP-report endpoint — shell, no-store. CSSOM caveat: `style-src-attr 'none'` не блокирует `element.style.setProperty`; запрет direct property assignment — code convention + DOM-sink lint в CI; CSP не гарантирует защиту от CSSOM; G1/G2 — CSSOM/XSS-тест.

#### 9.2.2. Origin bridge (messaging, web)

**Canonical:** [`origin_bridge.md`](documents/security/origin_bridge.md). Ниже — сводка; при расхождении побеждает `origin_bridge.md`. Messaging origin — отдельный route group с собственным `wasm-entry`/`chat` profile и бюджетом; first-use требует active-device approve или re-unlock + key-backup restore.

1. Shell создаёт one-time `bridge_ticket`: 128-bit random, TTL ≤60 s, привязан к user/session/origin, single-use.
2. Shell передаёт ticket в messaging origin через `postMessage` с точным `targetOrigin`. Iframe: messaging проверяет `event.origin === shellOrigin` и `event.source === parent`. Separate window: shell ставит `COOP: same-origin-allow-popups`, сохраняет window reference, messaging проверяет `event.source === opener`. Ticket не попадает в URL.
3. Messaging обменивает ticket на short-lived bridge token (≤5 min) через HTTPS endpoint shell: `POST`, JSON, ticket — в body; shell проверяет `Origin`, отвечает CORS allow-list для messaging origin, credentials omitted; `Cache-Control: no-store`, `Referrer-Policy: no-referrer`; refresh-cookie на messaging origin не появляется. Scope: token с `aud=messaging` и route allow-list (`/api/messaging/*` + `/api/fscp/epoch-check`) даёт доступ только к shell-прокси messaging/epoch-check, не к `flora-api` напрямую. Shell проверяет bridge token и проксирует с `flora_access` → Bearer.
4. Ticket потребляется атомарно; повтор/истечение → 401 + security event. Endpoint rate-limited per user/origin; 128-bit ticket делает перебор нецелевым.
5. Продление: за 60 s до истечения bridge token messaging отправляет `postMessage({type: "bridge:renew"})` в shell: iframe — через `parent`, separate window — через сохранённую ссылку/`event.source`. Shell проверяет origin/source и rate-limit перед выдачей нового one-time ticket (TTL ≤60 s); messaging обменивает его тем же endpoint. Если shell недоступен/окно закрыто — re-auth, не тихая потеря сессии; refresh-cookie не появляется. Unlock lease: messaging origin держит unlocked-состояние не дольше TTL bridge token и idle-порога; при истечении или `renew` failure — zeroize plaintext/keys, очистка DOM, re-auth. `bridge:lock` — дополнительный сигнал, не единственный триггер.
6. CSP messaging origin — строка матрицы §9.2.1; сторонние скрипты запрещены.
7. Тесты: wrong origin/source, replay, expired, cross-tab, missing ticket, renewal, rate limit, ticket-in-URL absence, wrong audience/scope, epoch-check allowed under `aud=messaging`, denied under other scope, no direct `flora-api` CORS.
8. Ключи. Bridge token — только auth. Plaintext/raw E2E-ключи и non-extractable `CryptoKey` не передаются через `postMessage`/ticket: messaging origin делает независимый unlock; ключи живут в IDB этого origin. Первый вход на messaging origin (W7b2a2 bootstrap): origin генерирует device keys, регистрирует device и получает approve от active-устройства той же epoch; approve UI показывает fingerprint нового device key, пользователь сверяет его, approve подписывается active device (`e2e_security.md` §Devices); E2E root/conversation material восстанавливается из encrypted device-recovery envelope, адресованного новому device public key, либо через re-unlock + key-backup restore. Это не прямой перенос plaintext-ключей: передаётся только encrypted envelope, server-mediated, после approve; после approve shell-origin chat keys wipe-ятся; `/messages` редиректит на messaging origin; dual-origin chat запрещён. Если UX требует единого unlock — отдельный ADR с wrapped-key handoff и threat model.
9. Logout/account switch. Shell отправляет `bridge:lock`/`bridge:logout`; messaging origin блокирует/очищает keys/state, отклоняет bridge token с чужим `account_id`/`session_id`; bridge token привязан к `session_id`/epoch; shell отзывает при logout; lock/logout — ack + retry; messaging origin locks on 401/renew failure. После нового unlock старый namespace недоступен. Тест: logout → старые plaintext/keys недоступны; закрытый shell/crash и shell crash + idle → keys locked по lease; account switch → lock + re-unlock.

### 9.3. Native Mobile edge

Mobile native не использует browser shell. Поток: native UI → `flora-client-ffi` → `flora-api` native public listener (Bearer) → modules. Auth endpoints — native public listener; tokens — OS secure store, не UI; native core — единственный token owner, UI/bridge токенов не видят; [`token_lifecycle.md`](documents/security/token_lifecycle.md). `POST /media/sign` — Bearer/rate-limit/access; media origin cookie-free. Internal routes (media byte, bridge control-plane) на native listener отсутствуют. `FscpEpochCheck` для Mobile — native public `POST /fscp/epoch-check` (Bearer/rate-limit) вместо shell proxy; DTO тот же (`flora-messaging-contracts`/generated copy); server validation — `fscp-core` over primitives. Browser остаётся через shell `/api/fscp/epoch-check`. Валидатор: internal route на native listener — 404/403; epoch-check — public native route, не internal.

**Native token binding — DPoP (RFC 9449), ES256 (W0a gate, до production W9c1):** native public listener требует DPoP proof на каждом запросе (`htm`/`htu`/`iat`/`jti`/`ath`; `typ=dpop+jwt`, `jwk`) и проверяет `cnf.jkt`, `ath`, `htm`/`htu`, `iat` ±60 s, `jti` replay cache per `jkt`; plain Bearer отвергается. Per-device key — non-exportable в OS secure store (Android Keystore/StrongBox, iOS Secure Enclave); refresh family привязан к `jkt`; reinstall/потеря ключа — re-auth + device re-registration, old family revoked. App attestation (Play Integrity/DeviceCheck) — optional issuance-time check, не binding; Desktop — DPoP only. W9c1 (M1) — non-production (internal/TestFlight) до закрытия гейта; W9c2 не стартует без закрытого гейта; rate-limit/abuse controls обязательны.

**Auth-поток:** browser логинится через shell → shell вызывает `flora-api` auth → ставит `__Host-` cookie; SSR и wasm — один origin; wasm не хранит и не обновляет токены; `localStorage` для access/refresh запрещён. Mobile native — Bearer из OS secure store напрямую в `flora-api`; UI не видит токены. Messaging origin (web) получает short-lived token через origin bridge §9.2.2, не копию refresh-cookie; продление — `bridge:renew`; refresh-cookie не появляется.

**Route table:** nginx направляет browser-трафик в shell; shell использует shell-facing listener для `/auth/*`; native — native public listener; `/api/*` браузера проходит через shell; mobile native ходит в `flora-api` напрямую (отдельный hostname/port). Browser-facing `flora-api` — Bearer-only после W7a и изолирован; до W7a cookie-fallback — только shell-facing + isolation; W7a снимает cookie-fallback; Stage 2B завершает legacy bare cookies; прямой запрос с media cookie → 401. Browser-path isolation — committed production-условие; shell — единственная browser auth edge **на каждом app origin**. Media-cookie не выпускается; media — signed URL; legacy media-cookie — один релиз, затем очищается. Messaging origin — отдельный hostname/route table; API-трафик через shell-прокси; deep link без access-cookie рендерит анонимный SSR и авторизуется same-site fetch.

**Кэш:** auth SSR — `Cache-Control: private, no-store`, `Vary: Cookie`; `ClientCacheSnapshot` не содержит ключей/токенов/E2E-plaintext; bytes-бюджет — `budgets.md`. Per-route dual-run Next.js ↔ Rust shell — только Stage 2B render parity; один browser auth edge; cookie-контракт — активный shell. Shell→api — co-located или в пределах hop-бюджета; иначе TTFB включает сетевой хоп.

---

## 10. Продуктовая топология будущего

```mermaid
flowchart TB
    subgraph products [products]
        FGCE["fgce — existing engine; Desktop shell future"]
        FSCP["fscp — protocol + client FSM"]
        CL["Flora.Client — contracts, core, wasm/FFI adapters"]
        KERN["FEP / FPP / FRC kernels"]
        Social["Flora.Social — app product (server)"]
        SRV["FIRA / FSA / FGP (server)"]
    end
    subgraph libs [libs — host-neutral Rust]
        UIC["flora-ui-contracts (future desktop)"]
        ViewId["view-id"]
        RenderC["render-contracts — Stage 2B web"]
        Fgui["fgui (future desktop)"]
        FGUI["fgm/fgfx/a11y (future desktop)"]
        FGT["fgt (future desktop)"]
    end
    subgraph apps [apps — хосты]
        Web["Web — Leptos + wasm-entry (shell)"]
        Gov["Gov — Leptos + wasm-entry (shell)"]
        Msg["Messaging origin — Leptos + wasm-entry (chat)"]
        Www["Www (static)"]
        MobA["Mobile Android — Compose"]
        MobI["Mobile iOS — SwiftUI"]
        SharedUI["_shared/ui — web (flora-ui)"]
        SharedServer["_shared/server — web shell"]
        WebServer["social_web/server — thin binary"]
        GovServer["gov_web/server — thin binary"]
    end
    Web --> CL
    Gov --> CL
    Msg --> CL
    Msg -.->|“bridge token via shell”| SharedServer
    Web -.->|"Stage 2B"| WebServer
    Gov -.->|"Stage 2B"| GovServer
    Web -.->|"Stage 2B"| RenderC
    Gov -.->|"Stage 2B"| RenderC
    SharedServer --> RenderC
    WebServer --> SharedServer
    GovServer --> SharedServer
    MobA -->|"FFI"| CL
    MobI -->|"FFI"| CL
    CL --> FSCP
    CL -.->|"адаптеры: kernels"| KERN
    Social --> SRV
    FGCE -.->|"future ADR"| UIC
    UIC -.-> ViewId
    Fgui -.-> UIC
    FGT -.-> UIC
```

Deployable infra вне product topology: nginx, media origin, Redis (ReplayStore/SSE fan-out), KMS (upstream/media signing), PostgreSQL `flora_core`; owners/gates — W7a; failure modes — §13.

| Продукт | Класс | Крейты | Политика зависимостей |
| --- | --- | --- | --- |
| FGCE | functional (Desktop shell future) | `fgce` + `fgce-wasm` — существуют; новые Desktop-крейты/волны не создаются | `deps = ∅`, `unsafe = forbid` в ядре; C ABI v3 |
| FGT | library (future desktop) | `fgt` (не создаётся) | external shaping/font; `flora-ui-contracts` (future) |
| FGUI | library (future desktop) | `libs/fgui`, `libs/fgm`, `libs/fgfx`, `libs/a11y` (не создаются) | external pure-Rust; `flora-ui-contracts` (future) |
| FSCP | functional | `fscp-contracts`, `fscp-core`, `fscp-crypto`, `fscp-client`; `fscp-mobile-ffi` — current preview-only (notification preview; retirement W9e); `fscp-client-wasm` — not created in rev 21.2 (no named consumer; session/chat FFI — `flora-client-ffi`) | Протокол целиком; `fscp-client` — I/O-free; RustCrypto + `ml-kem`; session/chat FFI — только `flora-client-ffi` |
| Flora.Client | functional | `flora-client-api-contracts`, `flora-client-bridge-contracts`, `flora-client-request`, `flora-client-state`, `flora-client-fscp-state`, `flora-client`, `flora-client-web` (web), `flora-client-http` (Stage 2B), `flora-client-native`, `flora-client-ffi` (Mobile), `flora-client-chat` | request — api-contracts; core — api-contracts + request + state; state — external; fscp-state — state + fscp-client; chat — + fscp-state; FSCP — у fscp-state/chat/web fscp/ffi chat; kernels — только в адаптерах; functional peer edges — allowlist, без циклов |
| Flora.Social | app | `flora-social` + модули | Сервер; границы §2.3 |
| Web/Gov | app | `apps/social_web`/`apps/gov_web` + shell/messaging `wasm-entry` + `flora-ui` | Leptos; Rust UI; TS transitional; shell и messaging — отдельные route groups |
| Mobile | app | `apps/mobile/android`, `apps/mobile/ios`, `apps/mobile/host`, `apps/mobile/modules` | Native UI + Rust core; no WebView; no wasm UI |
| Desktop | — | **Desktop shell/крейты не создаются**; FGCE engine/bindings существуют | reserved; future ADR |
| хосты | apps | `apps/*`, `apps/<App>/wasm-entry` (shell), messaging `wasm-entry` (chat), `apps/mobile/{android,ios,host,modules}`, `apps/_shared/{server,ui,tokens}` | платформа; `unsafe` — только host/адаптеры; contracts — в libs/artifacts |
| библиотеки | libs | `libs/view_id`, `libs/render_contracts` | host-neutral; только внешние + contracts; `libs/ui-contracts`/fgui/fgt — future |

### 10.1. Инвентарь крейтов

| Крейт | Владелец | Зависимости | ABI | Conformance |
| --- | --- | --- | --- | --- |
| `fgce` / `fgce-wasm` | FGCE (existing) | — | C ABI v3 | FGCE §12; Desktop shell future, no new waves |
| `view-id` | libs | только внешние | — | `NodeId` fixtures; web Stage 2B |
| `render-contracts` | libs | только внешние | — | `ViewRenderer` fixtures; web Stage 2B |
| `flora-ui-contracts` | libs future desktop | не создаётся | — | future |
| `fgt` / `fgt-wasm` | libs future desktop | не создаётся | — | future |
| `libs/fgui`, `libs/fgm`, `libs/fgfx`, `libs/a11y` | libs future desktop | не создаются | — | future |
| `fscp-client` / `fscp-crypto` | FSCP | `fscp-contracts`; `fscp-client → fscp-crypto`; RustCrypto; `ml-kem`/`ml-dsa` — feature `fcs2` | — | FSCP vectors + differential; `fscp-client-wasm` — not created in rev 21.2 (no named consumer); `fscp-mobile-ffi` — current preview-only (notification preview), retirement W9e; session/chat FFI — `flora-client-ffi` feature `chat` |
| `flora-client-web` | Flora.Client | `core` — `flora-client`, `flora-client-request`, `flora-client-state`; `fscp` — + `fscp-client`, `flora-client-fscp-state`; `chat` — + `flora-client-chat`; wasm-шимы | wasm-bindgen-библиотека; профили; не `wasm-entry` | `contract-parity`; build gate; shell/messaging — отдельные артефакты |
| `flora-client-bridge-contracts` | Flora.Client | generated bridge DTO; только внешние | Rust/TS/Kotlin/Swift codegen checked-in | bridge schema parity |
| `flora-client-api-contracts`, `flora-client-request`, `flora-client-state`, `flora-client-fscp-state`, `flora-client`, `flora-client-http`, `flora-client-native`, `flora-client-ffi`, `flora-client-chat` | Flora.Client | request — api-contracts; core — api-contracts + request + state; state — external; fscp-state — state + fscp-client; chat — + fscp-state; ffi — native + fscp-state + bridge DTO, chat feature; http — request + api-contracts | `flora-client-ffi` event/command ABI; bridge schema; `flora-client-web` wasm-bindgen | `contract-parity` + e2e; `StateStore` migration; `bff-contract` parity; bridge schema; `ffi-abi`; per-crate adjacency |
| `flora-contracts-schema` | backend tooling | server `*-contracts`, `schemars` | — | `contract-schema` CI; создаётся W0b |
| `media-signing-contracts` | Flora.Social modules | media sign request/response DTO; создаётся W2a1s | — | media sign access/schema parity |
| `flora-tokens` | hosts/design | внешние | — | parity CSS ↔ Rust ↔ Kotlin ↔ Swift |
| `apps/_shared/ui` (`flora-ui`) | hosts web Stage 2B | DOM, `flora-tokens`; web only | — | component/snapshot; axe/ARIA |
| `apps/_shared/server` | hosts web Stage 2B | axum, `flora-client-http`, `libs/render_contracts`, `ShellPolicy`, generated `schema` | — | SSR/HTTP + `shell-contract` |
| `apps/social_web/server`, `apps/gov_web/server` | hosts web Stage 2B | thin binaries: `apps/_shared/server` + `ShellPolicy` (создаются W7a1; current: Next.js front-door `apps/web`/`apps/gov`) | — | shell-contract parity; listener probe; one auth edge per origin |
| `apps/social_web`/`apps/gov_web` UI | hosts | Leptos, `flora-ui`, `flora-client-web`, `libs/render_contracts`; Stage 2A — transitional Next.js | — | page parity; Lighthouse/axe/Playwright |
| `apps/social_web/wasm_entry`, `apps/gov_web/wasm-entry` | hosts Stage 2B | `flora-ui`, app view, `flora-client-web`; shell route group (non-chat) — `cdylib`; messaging — separate `chat` entry | wasm-bindgen; один артефакт на route group | CI собирает entry; один `.wasm` на route group; feature-matrix |
| messaging `wasm-entry` | hosts Stage 2B | `flora-ui`, messaging view, `flora-client-web` `chat`; отдельный `cdylib` route group | wasm-bindgen; один артефакт | CI собирает entry; `chat` budget; no shell-origin chat keys |
| `apps/mobile/android` | hosts Mobile | Kotlin/Compose, `flora-tokens`, generated FFI bindings | JNI/FFI | M1/M2; device a11y/IME; store |
| `apps/mobile/ios` | hosts Mobile | Swift/SwiftUI, `flora-tokens`, generated FFI bindings | FFI/Swift | M1/M2; device a11y/IME; store |
| `apps/mobile/host` | hosts Mobile | Kotlin/Swift platform adapters, generated bridge bindings | FFI | host-glue budget; permissions/lifecycle |
| `apps/mobile/modules` | hosts Mobile | camera/push/audio/files/background plugins | — | module tests; store review |
| `apps/_shared/ui-driver`, `fgce-adapter`, `text-adapter`, `canvas-ui` | — | **не создаются** | — | future desktop |

`SRV` — server-side продукты (fira/FSA/FGP); клиентские крейты к ним не ходят. FSCP владеет протоколом целиком; organizer wire/revision/AAD — `fscp-client`; `flora-client-chat` — кэш/UX; `fscp-client` — I/O-free. `fscp-client → flora-client` запрещён. `flora-client-state` — у core/web/chat/ffi; `flora-client-fscp-state` — у web/chat/ffi; не у shell/SSR. `chat.cache` пишет `flora-client-chat` через `flora-client-state`; `flora-client-fscp-state` владеет только `fscp.*`. `flora-client-ffi` собирается без `chat` для W9a; `chat` — W9c2. `fscp-client-wasm` не создаётся; `fscp-mobile-ffi` остаётся preview-only (notification preview) до W9e; `fgt-wasm` не собирается. Крипто — один владелец (FSCP); TS-крипто/FSM — fallback W2c1a, удаляются `W2c1b-security`. `fscp-core` validation API accepts primitives; edge `fscp-core → flora-messaging-contracts` запрещён.

**Rev 21.2 additions (carried into rev 21.3).** Canonical prose specs: `web_upstream_trust.md`, `origin_bridge.md`, `csp.md`, `ffi_abi.md`, `token_lifecycle.md`. `flora-client-bridge-contracts` — generated DTO для native UI; `flora-client-ffi` — UI path; `flora-client-host` — удалён. `ClientStateKind` ownership: `flora-client-fscp-state` — `fscp.profile`/`fscp.session`/`fscp.keyBackup`; `flora-client` — `session.meta`; `flora-client-chat` — `chat.cache` (write via `flora-client-state`). Mobile UI — native; `flora-ui` — web; `flora-tokens` — Rust/CSS/Kotlin/Swift. Desktop shell/крейты — не создаются; FGCE engine/bindings существуют. FFI — critical/droppable + snapshot/resync. Messaging origin — отдельный route group/artifact.

`apps/_shared/*` — host-side библиотеки, не продукты и не shells: `apps/* → apps/_shared/*` разрешены, обратные — нет; канонический путь — `apps/_shared/server` (не `apps/_shared/web/server`); `apps/<App>/wasm-entry → apps/<App>/view` — web same-app композиция; `apps/mobile/android|ios → apps/mobile/host` — native same-app композиция; импорт `apps/social_web` ↔ `apps/gov_web` запрещён; `unsafe` — только в платформенных адаптерах; бизнес-логики нет. `libs/render_contracts` — нейтральный trait-крейт web Stage 2B; app view не зависит от HTTP-крейта. `libs/* → apps/*` и `libs/* → products/*` запрещены.

**ABI-политика:** версия ABI независима от версии крейта; breaking — новый номер; хост держит N/N−1. Byte-ABI — только wasm/FFI; внутри Rust — типизированный API и read-only порты.

---

<!-- BEGIN GENERATED:architecture-registry -->

#### 10.1.1. Crate registry (generated from tools/architecture.toml)

Generated by `python tools/architecture_docs.py --write` from [`tools/architecture.toml`](tools/architecture.toml); edit the TOML, not this block. Rows: 80 existing + 0 planned.

| Crate | Product | Category | Platform | Status | Owner |
| --- | --- | --- | --- | --- | --- |
| `flora-economy` | FEP | functional-runtime | portable | existing | FEP owner |
| `flora-economy-contracts` | FEP | functional-contracts | portable | existing | FEP owner |
| `flora-economy-crypto` | FEP | functional-kernel | portable | existing | FEP owner |
| `flora-economy-wasm` | FEP | functional-kernel | wasm | existing | FEP owner |
| `flora-economy-witness` | FEP | functional-kernel | portable | existing | FEP owner |
| `flora-governance-contracts` | FGP | functional-contracts | portable | existing | FGP owner |
| `flora-governance-crypto` | FGP | functional-kernel | portable | existing | FGP owner |
| `fira-contracts` | FIRA | functional-contracts | portable | existing | FIRA owner |
| `fira-core` | FIRA | functional-kernel | portable | existing | FIRA owner |
| `flora-client` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-api-contracts` | Flora.Client | functional-contracts | portable | existing | Flora.Client lead |
| `flora-client-bridge-contracts` | Flora.Client | functional-contracts | portable | existing | Flora.Client lead |
| `flora-client-chat` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-ffi` | Flora.Client | functional-client | mobile | existing | Flora.Client lead |
| `flora-client-fscp` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-fscp-state` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-http` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-native` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-request` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-state` | Flora.Client | functional-client | portable | existing | Flora.Client lead |
| `flora-client-web` | Flora.Client | functional-client | wasm | existing | Flora.Client lead |
| `flora-auth` | Flora.Social | module-root | host | existing | Social lead |
| `flora-auth-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-chat-organizer` | Flora.Social | module-root | host | existing | Social lead |
| `flora-chat-organizer-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-content` | Flora.Social | module-root | host | existing | Social lead |
| `flora-content-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-messaging` | Flora.Social | module-root | host | existing | Social lead |
| `flora-messaging-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-music` | Flora.Social | module-root | host | existing | Social lead |
| `flora-music-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-notifications` | Flora.Social | module-root | host | existing | Social lead |
| `flora-notifications-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-social` | Flora.Social | product | host | existing | Social lead |
| `flora-users` | Flora.Social | module-root | host | existing | Social lead |
| `flora-users-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `flora-verification` | Flora.Social | module-root | host | existing | Social lead |
| `flora-verification-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `media-signing-contracts` | Flora.Social | module-contracts | host | existing | Social lead |
| `fpp-contracts` | FPP | functional-contracts | portable | existing | FPP owner |
| `fpp-core` | FPP | functional-kernel | portable | existing | FPP owner |
| `fpp-crypto` | FPP | functional-kernel | portable | existing | FPP owner |
| `flora-codec-tools` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-a-cli` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-a-core` | FRC | functional-kernel | portable | existing | FRC owner |
| `frc-a-polygon` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-i` | FRC | functional-kernel | portable | existing | FRC owner |
| `frc-i-integration` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-i-mobile-ffi` | FRC | functional-kernel | mobile | existing | FRC owner |
| `frc-i-polygon` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-i-wasm` | FRC | functional-kernel | wasm | existing | FRC owner |
| `frc-v` | FRC | functional-kernel | portable | existing | FRC owner |
| `frc-v-cli` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-v-polygon` | FRC | functional-kernel | host | existing | FRC owner |
| `frc-v-wasm` | FRC | functional-kernel | wasm | existing | FRC owner |
| `fsa-contracts` | FSA | functional-contracts | portable | existing | FSA owner |
| `fsa-core` | FSA | functional-kernel | portable | existing | FSA owner |
| `fscp-client` | FSCP | functional-kernel | portable | existing | FSCP owner |
| `fscp-contracts` | FSCP | functional-contracts | portable | existing | FSCP owner |
| `fscp-core` | FSCP | functional-kernel | portable | existing | FSCP owner |
| `fscp-crypto` | FSCP | functional-kernel | portable | existing | FSCP owner |
| `fscp-mobile-ffi` | FSCP | functional-kernel | mobile | existing | FSCP owner |
| `gov-web-server` | gov-web | apps-host | host | existing | Gov lead |
| `flora-api` | host | api | host | existing | host owner |
| `flora-contracts-schema` | host | backend-tooling | host | existing | host owner |
| `flora-grpc-bridge` | host | infrastructure | host | existing | host owner |
| `flora-migrate` | host | migrate | host | existing | host owner |
| `flora-parity` | host | parity | host | existing | architect |
| `flora-shared` | host | shared | host | existing | architect |
| `flora-shell` | host | apps-shared | host | existing | shell owner |
| `flora-tokens` | host | libs | portable | existing | web lead + design |
| `flora-trellis` | host | libs | portable | existing | web lead + design |
| `flora-ui` | host | apps-shared | wasm | existing | web lead |
| `render-contracts` | host | libs | portable | existing | web lead |
| `service-auth` | host | libs | portable | existing | shell owner |
| `view-id` | host | libs | portable | existing | web lead |
| `social-messaging-server` | social-web | apps-host | host | existing | web lead |
| `social-web-server` | social-web | apps-host | host | existing | web lead |
| `social-web-view` | social-web | apps-shared | portable | existing | web lead |
| `social-web-wasm-entry` | social-web | apps-host | wasm | existing | web lead |

Dependency edges from `[allowed_edges]` (category to category; `own-crypto` is the same module's crypto crate):

```mermaid
flowchart LR
  api --> libs
  api --> product
  api --> shared
  apps-host --> apps-shared
  apps-host --> functional-client
  apps-host --> functional-contracts
  apps-host --> functional-kernel
  apps-host --> libs
  apps-shared --> apps-shared
  apps-shared --> functional-client
  apps-shared --> functional-contracts
  apps-shared --> functional-kernel
  apps-shared --> libs
  backend-tooling --> functional-contracts
  backend-tooling --> module-contracts
  functional-client --> functional-client
  functional-client --> functional-contracts
  functional-client --> functional-kernel
  functional-contracts --> functional-contracts
  functional-contracts --> functional-kernel
  functional-contracts --> shared
  functional-kernel --> functional-contracts
  functional-kernel --> functional-kernel
  functional-kernel --> shared
  functional-runtime --> functional-contracts
  functional-runtime --> functional-kernel
  functional-runtime -.->|same module crypto| own_crypto["own-crypto (module crypto crate)"]
  functional-runtime --> shared
  infrastructure --> functional-contracts
  infrastructure --> module-contracts
  infrastructure --> shared
  libs --> functional-contracts
  libs --> libs
  migrate --> functional-runtime
  migrate --> module-root
  migrate --> shared
  module-contracts --> shared
  module-root --> functional-contracts
  module-root --> functional-kernel
  module-root --> module-contracts
  module-root -.-> own_crypto
  module-root --> shared
  parity --> module-root
  parity --> shared
  product --> functional-contracts
  product --> functional-kernel
  product --> functional-runtime
  product --> module-contracts
  product --> module-root
  product --> shared
```

<!-- END GENERATED:architecture-registry -->

## 11. Волны перехода

Полный план волн, DoD, graph, stop/go и zone→skill map — [`documents/plan/transition.md`](documents/plan/transition.md) §11. В target остаются только гейты: Stage 1 — minimum viable; Stage 2A — full committed; Stage 2B — committed web; W9 — committed native Mobile; Desktop — future. Числа — только `estimates.md`. **Web-волны:** `W7b2a1` — Tier 1 + Tier 2 non-chat; `W7c` — полный инвентарь (Tier 1 + Tier 2 + committed chat); Tier 3 — upstream ([ADR-29](documents/adr/adr_29_client_end_state.md)).

**W9 (Mobile native) — committed:**

| Волна | Скоуп | Выход (DoD) |
| --- | --- | --- |
| W9a | Rust core/FFI + bridge contract + native shell skeleton; `flora-client-ffi` UI ABI; `flora-client-bridge-contracts`; generated Kotlin/Swift; `apps/mobile/host` skeleton (target: `apps/mobile/host` после `W6c`/P6-0); `flora-client-native`; `TokenStore`/`SessionTransport`; i18n SoT (ICU MF1 + codegen; §7.4)/ADR-04 tokens; Mobile committed route list recorded at W9a start (signature waived 2026-12-09; `committed_routes.md`, Mobile section); FFI `state.snapshot`/resync | FFI/bridge schema + layout; Mobile route-list section recorded; command/event/cancel/backpressure; critical/droppable + snapshot; no secrets; `bridge_abi_version`/`ui_build_id`; `cargo build -p flora-client-ffi` Android/iOS; no wasm UI |
| W9b | Native modules: camera, push, audio, files, secure storage, background; host plugins; Expo wrappers removed | Module tests; permissions/background; host-glue budget; store policy |
| W9c1 | Native auth/tabs: Compose + SwiftUI screens; navigation; native a11y/IME; M1; **internal/TestFlight-only до закрытия DPoP token binding gate** | M1: native shell + 2–3 screens on device; VoiceOver/TalkBack; IME/selection/focus/RTL/zoom; cold start; crash-free; production auth — только после gate |
| W9c2 | Native messages/chat; `flora-client-ffi` feature `chat`; native media sign; committed W2d | Parity + E2E FSCP on device; bridge events/commands; a11y/IME; `/flora-fscp-e2e`; M2 part |
| W9c3 | Native feed/profile/settings/communities/music/notifications/people/community settings (27 файлов строки `W9c3`) + auxiliary | Parity-matrix (visual + behavior); a11y/IME; data-plane parity; M2 part |
| W9d | Cutover; remove Expo/RN and all RN UI components (`apps/mobile/components`, 120); store packaging | Expo/RN removed for committed routes (recorded W9a Mobile route list); RN components absent; no TS/Expo residual; store review; M2 |
| W9e | Remove TS packages/tests/configs (RN UI already removed at W9d): `@flora/client-core` (only when no supported residual consumer), `products/frc/ts`, `packages/flora_design`, `fscp-mobile-ffi` crate/artifacts, `*_test.ts`, configs; `products/fscp/ts` already removed at `W2c1b-security`; `products/fgce/bindings/ts` — existing generated bindings; remove only when no supported consumer, иначе deferred residual с owner/date; no new Desktop work | Allowlist hand-written empty for committed routes (recorded W9a Mobile route list); no chat residual; `fscp-mobile-ffi` absent; generated list fixed; CI gate green; Node — Playwright/tooling |

**Web waves** — W6b/W7a/W7b1/W7b2a/W7b2b/W7c/W8 — как в `transition.md`; Leptos primary; G1/G2 quality gates; production chat W7b2a2; messaging origin — отдельный route group/artifact; Tier 1 feature set — W0a; `W2c1b-security` after fallback window; `W2c1b-chat` after W7b2a2. **Критический путь W7c:** `W7c ← W2c1b-security`; `W7c ← W2c1b-chat ← W7b2a2 ← ADR-10`; `W7c ← W7b2b`; `W2c1b-chat` включает 30-day canary. ADR-10 принимается в W0a, не just-in-time; задержка ADR-10/chat/canary сдвигает W7c независимо от Tier 1 non-chat; граф — `transition.md` §11. **W8 planning gate:** Gov Tier 1 route list — `recorded; signature waived 2026-11-26`; отдельной подписи не требуется (§0.5). **Stage 1/2A** — как в `transition.md`; Next.js transitional; Rust domain. **Desktop** — W3/W4/W5a/W5b/W6 не входят; future ADR after W7c/W9e.

**Zone → skill map:** W1a–W2d, W9c2 — `/flora-fscp-e2e`; Web W6b/W7a–W7c/W8 — `/apps-web-grid-placement`; Web chat W7b2a2/W7b2b/W7c — `/apps-web-messages-chat`; Mobile — `apps/mobile/agents.md` (native rules, rev 21.2).

**Human-only:** store build/review, device a11y/IME, native platform review.

---

## 12. Проверки

- **Web:** FSCP differential/vectors; contract schema/parity/placement; HTTP/cookie/SSE; wasm integrity/profiles; SSR thin TS; per-crate adjacency; CSP/origin/media signed URL; envelope/key rotation; hydration; G1/G2 a11y/IME/SEO; no-JS; SSR data-loading; legacy migration; Playwright/Lighthouse/axe.
- **Performance:** residual two-hop TTFB/LCP; upstream allowlist-rewriter p95 CPU/alloc на residual HTML; SSE ring-buffer cap/retention/resync; FFI event p95 command→event; snapshot TTL/invalidation/prefetch; field p75.
- **Field metrics:** web-vitals p75 + mobile cold start/INP/memory/crash-free, sampled; field p75 + lab; W0a plan.
- **Mobile native:** FFI/bridge schema + layout; command/event/cancel/backpressure; no secrets in UI; Kotlin/Swift generated bindings; native a11y/IME; device lab (VoiceOver/TalkBack, IME/RTL/selection/focus/zoom); cold start/INP/memory/app size/crash-free; store review; deep link/intent validation; markdown sanitizer; secure storage; wipe on logout; M1/M2.
- **Contracts:** `contract-schema` regenerate + diff; `contract-parity` fixtures; generated Rust/TS/Kotlin/Swift checked-in; round-trip fidelity; bridge schema parity; bff/shell/bridge schema N/N−1 + mixed-version matrix; contract placement; no hand-written DTO.
- **FSCP:** W1a/W1b vectors + property/negative/fuzz; differential transcript; purity CI; state round-trip/restore; canary; independent review; `/flora-fscp-e2e`.
- **Client state:** envelope/AAD/nonce/rotation; transient rotation handle dropped + Worker terminated (no zeroize claim); key meta MAC; cross-account/profile swap; legacy migration; no plaintext; Web Locks/one writer; crash/two-tabs; **cross-kind ordering `fscp.*` → `chat.cache` + crash-between-kinds; verified restore drill + read-only export/downgrade decision (W2c2); key-backup cadence/RPO + stale/offline restore drill**.
- **Security:** SEC-1 web/native; zeroize/redaction/RNG; `flora-api` browser-path isolation + Bearer-only after W7a; **shell→`flora-api` internal service auth (short-lived service JWT rotation/revocation) + non-shell probe**; native DPoP token binding (plain Bearer rejected; attestation optional); shell single auth edge per app origin; Next.js upstream read-only + form-scoped CSRF + header strip + sanitizer fuzz; token lifecycle (web token-free, native secure store); FFI critical/droppable + snapshot/resync; CSP/COOP/COEP per-browser status; SRI/hash-pin; Trusted Types; refresh rotation/reuse; media signed URL + batch sign; `Clear-Site-Data`; mixed-version negotiation; supply chain; Web/Gov CI/audit.
- **Web auth edge execution:** ReplayStore atomic consume (bridge ticket/form token) + Redis HA/SLO/multi-instance/restart + per-endpoint degradation matrix, fail-closed Redis outage, form-token TTL/anonymous binding/idempotency/in-flight, upstream data-plane cache isolation (no-store/Vary, cross-user test), residual two-hop TTFB/LCP, upstream kill switch/fail-closed rewriter, `fscp_fallback_disabled`.
- **Goal gates:** Web W7c/W8 — 0 hand-written production TS для committed route list; Mobile W9a — recorded Mobile route list (`committed_routes.md`, Mobile section; signature waived 2026-12-09); Mobile W9d/W9e — 0 TS/Expo against that recorded list, Kotlin/Swift UI is target; chat — W7b2a2/W9c2.
- **Gates:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo deny check`; `pwsh ./tools/validate_architecture_rust.ps1`; web wasm builds; Android/iOS FFI builds; `npm run ci` while TS remains; **явные CI-jobs для `apps/web`/`apps/gov` (typecheck/lint/test/audit), root `npm run ci` их не покрывает**; `npm run doc:lint` в составе `npm run ci`.
- **Failure/rollback:** dependency failure-mode matrix (KMS/Redis/IndexedDB) + selected signing mode/p95 before W7a; post-W7c/W9d artifact retention/deploy rollback; navigation/cache policy + budget in G2; SSE reconnect overhead p95 + Redis replay/resync budget; i18n SoT (ICU MF1) + codegen/parity gate (W0a for W6b/W9a); push token/payload/deep-link contract (W9b/M2); messaging first-use approve/key-backup timeout+fallback; key-backup RPO.
- **Document integrity:** каждый ADR существует и имеет статус; ADR-02 — `superseded by ADR-19 → ADR-22`; ADR-22 accepted; ADR-19 superseded; ADR-17 deferred; `status-matrix`/`target-summary`/`transition`/`estimates` синхронизированы; link-check/doc-lint реализован (`tools/doc_lint.mjs`, `npm run doc:lint` в `npm run ci`); W0a/W0b doc-lint дополняется проверкой numeric TTL, cross-doc contradictions и ADR status drift (сейчас — link-check); mermaid §3/§10 сверяются с §10.1; canonical specs (web-upstream-trust/origin-bridge/csp/ffi-abi/token-lifecycle) существуют и слинкованы; `media-signing-contracts` создаётся W2a1s; FGCE/`products/frc/ts`/`apps/*` пути reconciled. W0a exit gate включает link-check/doc-lint; W0b — `tools/architecture.toml` (owners/edges/ABI/state_kinds/decision IDs+canonical sources), generated `status-matrix`, doc-lint (`Tauri`/`WebView`/`Mobile Rust UI`/path drift/normative duplication) in CI; первые коммиты W0b создают их.

---

## 13. Риски и развилки

- **Mobile native ×2.** Kotlin + Swift — два UI-кодбейза, два design QA, два a11y/IME-теста, два релизных поезда. Это главная цена ADR-22; M1/M2 и `mobile-ref`/`mobile-low-end` — обязательны.
- **Mobile security.** Native token binding — DPoP (W0a gate before W9c1 production; W9c1 non-production until closed; residual acceptance does not close gate; no waiver); min supported app version/kill switch/forced update; store review latency; M1/M2.
- **FFI bridge.** `flora-client-ffi` — критический шов; ABI versioning, bounded backpressure, cancel, threading, no secrets; critical kinds not lost; event may coalesce into `state.snapshot`; resync; ошибка здесь блокирует W9c2.
- **Native parity.** Feature parity между Android/iOS и web; design tokens общие, компоненты — разные; нужна parity-matrix screen × behavior.
- **Web Leptos.** Экосистема, SEO/asset pipeline, a11y/IME, hiring; G1/G2 — quality gates; capped remediation; Dioxus — only hard fail + explicit decision.
- **Wasm size/startup (web).** Route-group budgets; route-group split — ADR; lazy crypto worker/новый runtime — ADR/exception; «lazy module split inside one artifact» не применяется; новый deployment entry — ADR; молчаливое повышение запрещено.
- **Desktop drift.** Кто-то начнёт строить новые Desktop-крейты/волны «заодно» — нарушение INV-31; CI/validator ловит новые Desktop-крейты. Существующий FGCE engine/bindings — не нарушение.
- **Estimates.** Mobile native ×2 требует rebaseline; числа — только `estimates.md`; Stage 1 + 2A — первая ценность.
- **Status drift.** ADR-02/16/19/17 должны быть помечены корректно; ADR-02 — `superseded by ADR-19 → ADR-22`; ADR-16 — accepted; иначе docs расходятся с target.
- **Next.js upstream.** Read-only `UpstreamContext` + form-scoped CSRF уменьшают blast radius, но компрометация Next.js остаётся auth-edge incident; residual Tier 3 требует signed acceptance и compromised-upstream test; upstream data-plane cache — `private, no-store` + `Vary: Cookie`, cross-user isolation test.
- **Proposed ADR gates / gRPC.** ADR-10 (chat isolation) — **accepted 2026-11-22 (content); waiver не допускается; замена — только superseding ADR с эквивалентной изоляцией**. ADR-04 (design SoT) — proposed gate: accept/waive в W0a, иначе W6b **и W9a tokens** blocked; gRPC/protos fate — W0a.
- **Route-group split / component parity.** Triggers — `budgets.md` (design target/hard cap, TTI/TBT); route-group split — ADR; lazy module split inside one artifact не применяется; lazy crypto worker/новый runtime — ADR/exception; new deployment entry — ADR; component parity matrix (states/tokens/a11y/keyboard/RTL) Leptos ↔ Compose ↔ SwiftUI — W9a.
- **Dependency failure modes.** KMS (UpstreamContext/RenderContext/media signing), Redis (SSE fan-out), IndexedDB (state storage): failure-mode matrix **обязательна до W7a** (KMS/Redis) и **до W7b2a2** (IndexedDB/full); выбирается режим подписи (KMS-per-request vs shell-held rotating key), p95 и fallback; без matrix W7a/W7b2a2 blocked.
- **One-way cutovers.** W7c/W9d удаляют Next.js/Expo; нужен artifact retention + deploy rollback предыдущего build; это не permanent dual-stack.
- **Shell → `flora-api` service auth.** Internal routes (media sign, bridge control-plane, `/_internal/upstream/*`, epoch-check proxy) защищены network allow-list; до W7a добавить service identity (short-lived service JWT: EdDSA, KMS `kid`, TTL ≤5 min) и probe «non-shell → 403/404»; network-only trust — только signed residual-risk acceptance (security + platform), иначе W7a blocked.
- **Navigation without client cache.** `ClientCacheSnapshot` default for authenticated routes; opt-out only by W0a with measured budget; **G2 gate:** prefetch + navigation budget + snapshot TTL/invalidation; без этого G2 не закрывается.
- **i18n SoT.** Web — Rust view-layer, Mobile — native resources; **W0a decision (2026-11-15):** ICU MF1 subset SoT + codegen (Rust/Kotlin/Swift) + parity gate; W0a gate для W6b и W9a/M1; новые локали/экраны не расширяются без green parity.
- **Token lifecycle.** Web — shell/BFF sole refresh owner; `flora-client` web token-free; native — core + OS secure store; один refresh owner на платформу; иначе double rotation/reuse detection.
- **KEK rotation residual.** WebCrypto не zeroize; transient extractable DEK только в dedicated Worker + terminate; residual risk в threat model; при неприемлемом риске — re-encrypt envelope.
- **Key-backup RPO.** Rollback = re-unlock + restore; stale backup теряет данные; W0a фиксирует cadence/RPO + last-backup UX + stale/offline restore drill.
- **ReplayStore on auth path.** Redis становится auth-path зависимостью: HA/SLO, fail closed, failure-mode matrix; form submissions деградируют до 503, bridge renewal — до 401; сеть/стор — не silent fallback. **W7a gate:** HA/SLO, multi-instance/restart tests, per-endpoint degradation matrix, runbook.
- **TS fallback forced reload.** `fscp_fallback_disabled` прерывает старые вкладки; нужен явный UX и evidence rollback; новые сессии — только Rust.
- **Snapshot-only navigation.** G2 может не пройти navigation budget; remedy — prefetch/route-group split/SSR, не второй cache; иначе ADR.
- **Dioxus errata.** ADR-23 accepted 2026-11-15; Dioxus — contingency, activation only by recorded framework-spike decision; статус однозначен относительно ADR-22; один substrate в production.
- **Media N+1 / expiry.** Batch sign для list/feed; snapshot хранит media ids, не signed URLs; refresh-on-403 явный; no-JS поведение — W7b2a2; page-level sign p95.
- **Browser parity.** CSP/TT/COEP не универсальны; per-browser status (`enforced`/`fallback`/`residual`); WebKit/Firefox tests; если браузер игнорирует директиву — гейт не пройден.
- **Web/Gov CI.** Root `npm run ci`/`npm audit` не покрывают `apps/web`/`apps/gov`; нужны явные CI-jobs; иначе TS/Next.js gates слепые.
- **Doc drift.** FGCE/`products/frc/ts`/`apps/*` пути и ADR-02/16/01 статусы reconciled; canonical specs слинкованы; link-check/doc-lint в W0a; W0a/W0b добавляет проверку numeric TTL/cross-doc contradictions (сейчас — link-check).

---

## 14. Что останется не-Rust

| Что | Почему |
| --- | --- |
| JS-загрузчик wasm, Service Worker | Браузер исполняет JS; инициализация модуля и SW — JS по определению. |
| Kotlin/Compose UI (Android) | Native mobile UI — committed ADR-22. |
| Swift/SwiftUI UI (iOS) | Native mobile UI — committed ADR-22. |
| Kotlin/Swift host glue | Платформенные API: lifecycle, permissions, camera, push, audio, files, secure storage, background, packaging. |
| Generated wasm-bindgen/FFI/bridge bindings | Generated; не hand-written. `products/fgce/bindings/ts` — existing generated bindings; no new Desktop work. |
| `createImageBitmap`, `WebAudio`, `MediaRecorder`, `html-to-image` | Браузерные API без Rust-эквивалента; share-карточки — DOM-to-image. |
| Playwright, CI-скрипты, `scripts/*.mjs` | Tooling, не продуктовая логика. |
| `apps/www` static | `public/index.html` + `/health`; отдаётся nginx. |
| Next.js/React UI | Transitional до per-route cutover; удаляется в `W7c`/`W8` для committed route list; Tier 3 — upstream behind Rust shell до отдельного commitment; Tier 2 non-chat — в DoD ([ADR-29](documents/adr/adr_29_client_end_state.md)). |
| Expo/RN | Transitional до `W9d`; удаляется. |
| Desktop | Desktop shell не разрабатывается; FGCE engine/bindings существуют; future ADR. |

---

## 15. Связь с документами

| Тема | Документ |
| --- | --- |
| ADR-22 — Web Leptos, Mobile native, Desktop reserved | [`ADR-22`](documents/adr/adr_22_platform_ui_substrates.md) |
| ADR-23 — framework contingency (`accepted` 2026-11-15, errata to ADR-22) | [`ADR-23`](documents/adr/adr_23_framework_contingency.md) |
| ADR-02 — superseded by ADR-19 → ADR-22; FFI model retained | [`ADR-02`](documents/adr/adr_02_mobile_ui.md) |
| ADR-19 — superseded by ADR-22 | [`ADR-19`](documents/adr/adr_19_rust_mobile_ui.md) |
| ADR-17 — deferred/reserved by ADR-22 | [`ADR-17`](documents/adr/adr_17_desktop_product_start.md) |
| ADR-18 — Rust web UI committed | [`ADR-18`](documents/adr/adr_18_rust_web_ui_committed.md) |
| ADR-00/01/05/06/07/08/16/20/21 | [`documents/adr/`](documents/adr/) |
| ADR-10/11/14 — accepted 2026-11-22 (content; named sign-off pending) | [`documents/adr/`](documents/adr/) |
| ADR-03/04/09/12/13/15 (proposed) | [`documents/adr/`](documents/adr/) |
| Target one-page | [`target_summary.md`](documents/plan/target_summary.md) |
| Статусы | [`status_matrix.md`](documents/plan/status_matrix.md) |
| Волны, проверки, риски | [`transition.md`](documents/plan/transition.md) |
| Stage 2B web | [`stage2b_rust_ui.md`](documents/plan/stage2b_rust_ui.md) |
| Desktop future reference | [`desktop_track.md`](documents/plan/desktop_track.md) |
| Client state envelope | [`client_state_envelope.md`](documents/security/client_state_envelope.md) |
| Web upstream trust | [`web_upstream_trust.md`](documents/security/web_upstream_trust.md) |
| Origin bridge | [`origin_bridge.md`](documents/security/origin_bridge.md) |
| CSP/origin matrix | [`csp.md`](documents/security/csp.md) |
| FFI ABI | [`ffi_abi.md`](documents/security/ffi_abi.md) |
| Token lifecycle | [`token_lifecycle.md`](documents/security/token_lifecycle.md) |
| Legacy state migration | [`legacy_state_migration.md`](documents/security/legacy_state_migration.md) |
| Media signed URLs | [`signed_urls.md`](documents/media/signed_urls.md) |
| Бюджеты | [`budgets.md`](documents/perf/budgets.md) |
| Оценки | [`estimates.md`](documents/plan/estimates.md) |
| Committed route list | [`committed_routes.md`](documents/plan/committed_routes.md) |
| W0a decisions | [`pre_execution_decisions.md`](documents/plan/pre_execution_decisions.md) |
| W0a record | [`w0a_decision_record.md`](documents/plan/w0a_decision_record.md) |
| Implementation plan | [`implementation_plan.md`](documents/plan/implementation_plan.md) |
| Changelog | [`next_architecture_changelog.md`](documents/plan/next_architecture_changelog.md) |
| FSCP | [`fscp.md`](documents/security/fscp.md), [`groups_and_organizer.md`](documents/security/groups_and_organizer.md), [`e2e_security.md`](documents/security/e2e_security.md) |
| Crypto suite FCS-2 | [`ADR-21`](documents/adr/adr_21_crypto_suite_pq_migration.md) |
| As-is архитектура | [`architecture.md`](architecture.md) |
| Mobile rules | [`apps/mobile/agents.md`](apps/mobile/agents.md) |
| Правила границ | [`agents.md`](agents.md); [`architecture.md`](architecture.md) §2.3 |
