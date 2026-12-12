# Stage 2B — Rust web UI (committed)

**Статус:** `committed` по [`ADR-18`](../adr/adr_18_rust_web_ui_committed.md); входит в committed target rev 21.3 (2026-11-15). Web/Gov UI пишется на Rust: Leptos — primary (product preference), Dioxus — only after hard fail + recorded ADR-23 decision (`proposed`); TS/React UI — transitional и удаляется per-route до `W7c`/`W8` для полного web-инвентаря (Tier 1 + Tier 2 + committed chat; user decision 2026-12-12); W2d — domain-only, production chat — W7b2a2; Tier 3 — вне 0-TS DoD; no residual для инвентаря; visual parity — [`visual_parity.md`](visual_parity.md). JavaScript остаётся только тонким клеем — загрузчик wasm, Service Worker, браузерные адаптеры, generated bindings, tests, tooling. **Mobile в этом документе не рассматривается: Mobile — native UI + Rust core (ADR-22).**

**Назначение:** детальный дизайн Leptos web UI и порядок cutover. Нормативная карта — [`next_architecture.md`](../../next_architecture.md); product decision — [`ADR-18`](../adr/adr_18_rust_web_ui_committed.md); Desktop Track B — future reference [`desktop_track.md`](desktop_track.md) (not developed); Mobile — [`ADR-22`](../adr/adr_22_platform_ui_substrates.md).

## 1. Решение и гейты

Решение принято: **Web/Gov UI — Rust** (ADR-18). Stage 2B не является опцией и не требует отдельного named requirement; он входит в committed target.

Обязательные условия старта и качества:

1. **Framework spike обязателен** — только для выбора framework: формы/валидация, router, i18n/RTL, a11y/focus management, design system, testing, hot reload, dev velocity. Leptos/Dioxus — кандидаты; после spike — **один committed framework**; второй — contingency только после accepted errata/ADR (ADR-20 §10; ADR-23 — `proposed` errata). Возврат к TS/React UI запрещён без superseding ADR.
2. **Design system — critical path:** `flora-tokens` + `flora-ui` + `design/*.json` SoT начинаются до `W7b1-ssr` и завершаются до `W7b2a`.
3. **G1 и G2 — quality gates** по [`budgets.md`](../perf/budgets.md) и §1.1: TTFB/LCP/dev velocity для SSR-пилота; INP/TBT/startup/cross-route transfer для hydrated; a11y/IME/SEO — бинарные гейты, не сноска. Провал — capped remediation (≤2 цикла), затем продуктовое решение; не возврат к TS UI.
4. **Stop возможен только по новому ADR**, меняющему продукт; Stage 2A при этом не отменяется.

### 1.1. A11y/IME/SEO gate matrix (ADR-20)

Гейты бинарные; perf-числа — только [`budgets.md`](../perf/budgets.md). Гейт не закрывается одним perf-прогоном.

| Гейт | A11y | IME/RTL | SEO / no-JS |
| --- | --- | --- | --- |
| **G1** (SSR) | axe: 0 critical/serious; keyboard-only; screen-reader smoke (NVDA+Firefox/Chrome, VoiceOver+Safari); **SSR output encoding/XSS payloads** | — (read-only routes) | title/meta/canonical/OG; crawlable links; критический контент в HTML; no-JS контент; **raw HTML/`innerHTML` из user content запрещён** |
| **G2** (hydrated) | focus management и route transitions; 200% zoom/reflow; reduced motion; axe: 0 critical; **hydration XSS/sanitizer** | CJK composition; Arabic/Hebrew; dead keys; selection/caret; clipboard; undo/redo; autofill | hydration parity; критический контент не за wasm |
| **M1** (Mobile) | VoiceOver/TalkBack; focus/selection; zoom; **XSS/user-content sanitizer** | device IME; RTL; selection/caret | — |
| **M2** (Mobile) | полный committed route list на устройстве; **XSS/sanitizer на полном route list** | полный IME/RTL matrix | store review |

Провал — capped remediation (≤2 цикла; цикл — фиксированный scope + verification budget, календарный срок не гейт), затем продуктовое решение: framework/design/host, route-list cut или stop. W7b2a/W7b2b–W8 и W9c2 не стартуют без применимого гейта.

**Дополнительно к матрице (rev 20.1):** G1/G2 включают `style-src-attr 'none'` на dynamic list/drag/animation и `require-trusted-types-for 'script'` на hydration/user content. Framework spike обязан доказать оба пункта; иначе — смена framework/design, не `unsafe-inline`.

## 2. Scope

| Входит | Не входит |
| --- | --- |
| Rust DOM UI: Leptos/Dioxus — кандидаты; после spike — один committed framework (ADR-20 §10); `apps/social_web/view`, `apps/gov_web/view` (current: `apps/web`/`apps/gov` до `W6c`/P6-0, ADR-25) | Web canvas-острова, FGCE на web |
| `wasm-entry` — shell (non-chat) и messaging (`chat`) — отдельные `cdylib` route groups; UI + client domain в одном артефакте на route group | Второй wasm-модуль/`cdylib` на странице сверх route group |
| `flora-ui` — Rust design system; `libs/view_id`, `libs/render_contracts` | `flora-ui-contracts` (Desktop-only) в Track A |
| `apps/_shared/server` — Rust shell (axum) + `apps/social_web/server`, `apps/gov_web/server` (создаются W7a1; current: Next.js front-door `apps/web`/`apps/gov`) | Второй browser auth edge в production |
| Auth edge switch: Rust shell front-door; Next.js upstream **read-only** `UpstreamContext` + form-scoped `RenderContext`; `bff-contract` parity | Server-side session store; second auth edge |
| Hydration contract: `data-flora-id`, adopt DOM, no first re-render | Canvas-острова и DOM-зеркало |
| `UpstreamContext` + `/_internal/upstream/*` для Next.js upstream; Rust shell — front-door | Прямой доступ Next.js к `flora-api`, cookies или CSP |
| `entry-contract`: allowlist exports (`start`/`hydrate`/`on_sw_message`/`on_browser_event`) | Domain API exports в production entry |
| Design-SoT W6b: `design/*.json` → Rust/CSS (TS — reference) | `flora-web` как отдельный слой |
| Asset pipeline: static/sitemap/robots/image/font optimization — owner `apps/_shared/server`/nginx/static service; решение W7a | Второй статический сервер без ADR; image/font parity вне W7c/W8 |

## 3. Инварианты

1. **Один wasm-артефакт route group.** UI и client domain компилируются вместе; артефакт собирает `apps/<App>/wasm-entry` (shell) или messaging `wasm-entry` (`chat`) — один `cdylib` на route group; `flora-client-web` остаётся библиотекой.
2. **Один `wasm-entry` на страницу.** Route group — deployment entry, обслуживаемый одним `wasm-entry`; Tier 1 — shell (non-chat) + messaging (`chat`) route groups. Второй wasm-модуль — только новым ADR; на разных route groups допустимы разные артефакты, cross-route transfer — отдельный бюджет. Код UI/домена в разных wasm-артефактах не разделяется; дублирование допускается только с бюджетом.
3. **Один browser auth edge.** Stage 1/2A — Next.js front-door; Stage 2B — Rust shell front-door, Next.js — **read-only** upstream renderer с signed `UpstreamContext` (без токенов, только `GET`/`HEAD`/`OPTIONS`), form-scoped `RenderContext`, без cookies/CSP/CSRF session token и только через `/_internal/upstream/*`; `UpstreamContext` — KMS-backed key ring, `kid`, multi-instance/rotation/revoke; hop/TTFB бюджет — `budgets.md`; **две proxy-only топологии — callback или shell-prefetch; прямой `Next.js → flora-api` запрещён**. Production dual-run auth запрещён.
4. **DOM-first.** Canvas-островов на web нет; музыкальная визуализация — DOM/SVG; превью композера и коллажи — DOM/CSS.
5. **`ViewRenderer` — в `libs/render_contracts`.** App view не зависит от HTTP-крейта; `apps/_shared/server` владеет HTTP/SSR-пайплайном.
6. **App view не импортирует `flora-ui-contracts`.** Track A не компилирует Desktop-контракты.
7. **`NodeId` — из `libs/view_id`.** `data-flora-id` ставится только на hydration roots и интерактивные узлы; полный per-node id — по измеренной необходимости.
8. **Hydration contract.** SSR эмитит `data-flora-id`; client adopt-ит DOM без первого re-render; mismatch — fail в dev/CI, telemetry в prod; `ClientCacheSnapshot` — единственный client-side cache; optional per route; client-side read-through не вводится.
9. **CSP/TT baseline.** `style-src` nonce/hash + `style-src-attr 'none'`; inline `style` attributes запрещены; `unsafe-inline` запрещён; `data:` в `img-src` для user content запрещён; `require-trusted-types-for 'script'`. Dynamic values — classes + `flora-ui::style_props` (`style.setProperty('--flora-*', …)` only; no direct `style.*` assignment). **SSR output encoding:** Rust view-layer/`flora-ui` выводят user content только escaped text/attributes; raw HTML/`innerHTML` запрещён; markdown — allowlist-sanitizer; XSS payloads — G1/G2. **Upstream trust:** Next.js upstream — trusted for content markup, untrusted for executable content; shell strips/rejects `<script>`/inline handlers or serves upstream with hashed CSP; forms/links allowed, потому что upstream — часть auth edge; compromise Next.js = auth-edge incident until `W7c`; Next.js security maintenance owner/SLA; CSSOM `style.setProperty` is a code convention, not blocked by `style-src-attr`; **compromised-upstream test:** script/inline handler, form action, link, meta refresh, base; external action blocked by CSP `form-action 'self'`; same-origin action is covered by the trust statement; G1/G2 test both. **Rev 21.3:** per-route/global upstream kill switch; rewriter fail closed (no raw pass-through); ADR-23 governs Dioxus contingency. **P0-D10 (2026-11-22): mitigate** — shell-owned `FormSchema`/field allowlist; **P0-D11: `403` после окна идемпотентности**; детали — [`web_upstream_trust.md`](../security/web_upstream_trust.md) §7.
10. **G1/G2 — quality gates Stage 2B.** G1 — SSR-пилот; G2 — hydrated. Провал — capped remediation и повторный прогон, не возврат к TS UI; G2 closed waiver-based 2026-11-26; W7b2a/W7b2b–W8 не блокируются в реализации. **W2b2/W2c2 — Stage 2A и не гейтятся G1.** **2026-11-22 user decision — architecture-first:** non-production migration may proceed before G2; G2 closed waiver-based 2026-11-26; production release is operator-run; product-value/design validation moves after architecture + TS removal ([`implementation_plan.md`](implementation_plan.md) §13).
11. **Entry facade только в production entry.** Production `wasm-entry` exports only entry facade (`start`/`hydrate`/`on_sw_message`/`on_browser_event` + `entry_abi_version`); domain wasm-bindgen exports — feature-gated и исключены из production entry; generated bindings остаются для JS-клея и тестов (ADR-20).
12. **No-JS SSR.** Gov/public routes рендерят контент и формы без wasm; wasm — enhancement; auth routes отдают читаемую ошибку при провале загрузки (ADR-20). Формы: `POST` → server validation → `303`/re-render с ошибками; CSRF — form-scoped single-use token из `RenderContext`, session `__Host-flora_csrf` остаётся в shell; anonymous Gov/public получает form token от shell до рендера; state-changing GET запрещены; поиск — GET с идемпотентной семантикой.
13. **SSR data-loading.** Authenticated routes — buffered SSR + snapshot после данных; public/SEO — streaming opt-in без snapshot; error boundary/fallback; режим фиксируется в W7a (ADR-20).
14. **Capped remediation.** ≤2 цикла на гейт, затем продуктовое решение; открытый «remediation only» запрещён (ADR-20).
15. **Goal (a) — только Stage 2B.** «0 hand-written TS в Web/Gov» применяется к committed route list Stage 2B; Stage 2A сохраняет TS-presentation.
16. **Per-route sunset.** Next.js fallback по маршрутам имеет sunset window; после паритета маршрут удаляется из Next.js.
17. **End-state closure (rev 20.5; Tier 2 committed 2026-12-12; [ADR-29](../adr/adr_29_client_end_state.md)).** W7c удаляет Next.js для полного web-инвентаря (Tier 1 + Tier 2 + committed chat); production chat — W7b2a2 on messaging origin; W2d — domain-only; no residual для инвентаря; visual parity + data-plane parity matrix closed; после freeze новых Next.js-страниц нет. Tier 3 Web-маршруты (вне инвентаря на cutover) остаются upstream за Rust shell (`UpstreamContext`/`RenderContext`, no cookies/CSP/CSRF), не второй shell; Gov — отдельное committed-приложение W8 со своим route list. `W2c1b-security` — non-chat TS crypto/FSM removal после fallback-окна (not gated on `W7b2a2`); `W2c1b-chat` — 30-day canary после `W7b2a2` + chat TS removal; `W7c` depends on both. `products/fscp/ts` removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` at W9e — только при отсутствии supported residual consumer.
18. **Entry contract (rev 21).** Production `wasm-entry` экспортирует только entry facade; domain exports feature-gated. Mobile native app + FFI — отдельный entry contract; `flora-client-host` удалён, web-entry на Mobile не распространяется.
19. **Auth-edge cutover (rev 20.1).** Rust shell — front-door с W7a; Next.js — upstream renderer с signed `UpstreamContext` (без токенов), без cookies/CSP/CSRF и только через shell internal proxy.

## 4. Волны

| Волна | Scope | Gate |
| --- | --- | --- |
| **W7a** | Rust shell на `apps/_shared/server`: SSR/SEO/cookies/CSRF/CSP/прокси, `bff-contract` parity, `flora-client-http`, media signed URL, SSE, auth adversarial suite; **asset pipeline: static/sitemap/robots/image/font optimization owner**; **auth-edge switch: Rust shell front-door, auth endpoints shell-owned, Next.js upstream read-only `UpstreamContext`/form-scoped `RenderContext`/`/_internal/upstream/*`; header strip; Next.js data calls rewired to internal proxy; no-JS proactive refresh** | HTTP-conformance, cookie/CSRF/SSE fixtures, single auth edge, CSP matrix, upstream-context test (aud/signature/exp/route scope/read-only), form-token single-use, header-strip test, login form posts to shell, asset parity |
| **W7b1-ssr** *(Stage 2B, G1)* | Rust DOM shell + view-layer + `flora-ui` scaffold (после W6b scaffold) + `libs/render_contracts`; 2–3 read-only routes без wasm | TTFB/LCP/dev velocity; a11y/SEO/no-JS §1.1; паритет; G1 |
| **W7b1-hydrated** *(Stage 2B, G2)* | `wasm-entry` UI + `core`; hydration contract; `entry-contract`; cross-route transfer | INP/TBT/startup; wasm size; a11y/IME §1.1; goal-метрика; product-value gate; entry export allowlist |
| **W7b2a** *(post-G2)* | Остальные **Tier 1 non-chat** route groups; Tier 1 feature set fixed in W0a; **Tier 2 non-chat — committed 2026-12-12 ([ADR-29](../adr/adr_29_client_end_state.md)): floor — инвентарь `apps/web/app` на cutover, ни один маршрут не выброшен**; **production chat (W7b2a2) + messaging origin — отдельный route group/artifact**; W2d — domain-only; `chat`-профиль; **messaging-origin bootstrap (new device keys + approve + key-backup restore; old chat keys wiped; first-use fallback)** | FSM SoT gate; 30-day canary; wasm/INP бюджеты; a11y/IME/SEO §1.1; visual parity + data-plane parity; bootstrap/approve/key-backup tests; no shell-origin chat keys |
| **W7b2b** *(post-G2)* | DOM fragments (превью композера/коллажи); messaging/media origin hardening | a11y/keyboard/Playwright; origin bridge; media signed URL |
| **W2c1b-security** *(Stage 2B cleanup; non-chat)* | Удаление non-chat legacy TS crypto/FSM (`apps/web/lib/fscp`, `products/fscp/ts`) после fallback-окна; **not gated on `W7b2a2`**; feature-disable вместо kill-switch | TS fallback absent in CI (non-chat); **W2c1b-security precedes W7c** |
| **W2c1b-chat** *(Stage 2B cleanup; chat)* | 30-day canary after `W7b2a2`; удаление chat-only TS (inventory из `W2c1b-security`); sealed vault `profiles`/`meta` wipe после canary exit | canary exit/abort — [`transition.md`](transition.md) §13; **W2c1b-chat precedes W7c** |
| **W7c** | Паритет страниц и a11y; удаление Web-legacy; per-route sunset; **data-plane parity per route; freeze commit (новые страницы — только Rust)**; **asset/image/font/sitemap parity**; **Tier 3 (маршруты вне инвентаря на cutover) — read-only Next.js upstream за Rust shell, не второй shell; signed acceptance**; depends on `W7b2a2` + `W2c1b-security` + `W2c1b-chat` + `W7b2b` | hand-written production TS в Web = 0 для полного инвентаря (Tier 1 + Tier 2 + committed chat); **Next.js shell removed для инвентаря; новых Next.js-страниц нет; Tier 3 — вне DoD; no chat residual**; **visual parity matrix closed; data-plane parity evidence**; a11y/IME/SEO §1.1; asset parity |
| **W8** | Gov-шелл: `apps/gov_web/server` (current: `apps/gov` front-door; target binary — W7a1/W8) + Gov view-layer; **Gov route list recorded (signature waived 2026-11-26); Gov — separate committed app, not Tier 3 Web**; **live franking moderation: queue/get/claim/release/resolve/audit/disclosure в shell; Next.js-действия не остаются** | HTTP-conformance; Lighthouse; a11y/IME/SEO/no-JS; hand-written production TS в Gov = 0; **moderation live data-plane parity + action/replay tests** |
| **W6b** *(critical path)* | Design-SoT: `design/*.json` → Rust/CSS (TS — reference); `flora-tokens`; полный `flora-ui` component set; старт до W7b1-ssr, финиш до W7b2a | parity CSS ↔ Rust ↔ Tokens, component/snapshot, a11y component matrix |

**Оценки:** Stage 2B — 57–90 FTE-недель (W7a 6–10 + W7b1-ssr 5–8 + W7b1-hydrated 5–8 + W7b2a 12–18 + W7b2b 8–12 + W7c 10–16 + W8 6–10 + W6b 5–8); единственный источник — [`estimates.md`](estimates.md); execution premise — ADR-20 §1. Числа здесь не являются гейтом.

## 5. Риски

1. **Rust UI ecosystem.** Leptos/Dioxus менее зрелые для форм, router, i18n/RTL, a11y, focus management, component libraries, testing. Митигация — framework spike до старта; после spike — один committed framework; второй — contingency (ADR-20 §10), не параллельная реализация.
2. **Design system.** Переписывание `flora-ui` в Rust — большой объём; W6b 5–8 недель может быть оптимистичным. Митигация — scaffold перед Stage 2B/G1, измерение component coverage, отдельная оценка до W6b.
3. **a11y/IME/RTL.** Браузер даёт их бесплатно; Rust UI должен воспроизвести. Митигация — parity-matrix, axe/ARIA, screen reader, real IME (human).
4. **Dev velocity.** Rust-отладка UI, hot reload и дизайн-итерации дороже React. Митигация — G1 измеряет dev velocity; при провале — смена framework/design-подхода и повторный G1.
5. **Performance.** Rust SSR + wasm может ухудшить TTI/INP относительно Next.js. Митигация — G1/G2 как quality gates; цель — maintainability, не ускорение.
6. **Dual-run auth.** Next.js и Rust shell на миграции. Митигация — один auth edge, `bff-contract` parity, per-route sunset.
7. **Hydration mismatch.** `data-flora-id` и adopt-DOM. Митигация — fail в dev/CI, telemetry в prod, тесты `list → detail → back`.
8. **CSP style compatibility.** React/Next.js inline styles vs `style-src` nonce/hash. Митигация — framework spike, class-only styling + `style-src-attr 'none'`; `'unsafe-hashes'` — только с явными hashes и ADR.
9. **A11y/IME/SEO parity.** Это самые тяжёлые обязательства Rust UI; perf-гейты их не доказывают. Митигация — §1.1, manual SR/IME matrix, capped remediation; провал — route-list cut или смена framework/design, не молчаливое понижение.
10. **No-JS и public SEO.** Rust UI может сделать Gov/public зависимыми от wasm. Митигация — progressive enhancement, no-JS G1/W8, critical content в HTML.
11. **SSR data-loading.** **Закрыто ADR-20 §8:** authenticated routes — buffered SSR + snapshot после данных; public/SEO — streaming opt-in без snapshot; error boundary/fallback; режим в W7a; G1 TTFB/LCP.
12. **Execution/verification.** 57–90 FTE-недель Stage 2B — единицы сложности/проверки, не календарь. Реализация — ИИ-агентами; скорость не приоритет. Митигация — ADR-20 §1: W0a фиксирует agent waves/review/verification и Tier 1 route list; W0b без этой записи не стартует.
13. **UI wasm budget (rev 20.1).** Route-group cap 2.0 MB; chat profile ≤1.3 MB → **UI sub-budget ≤0.7 MB compressed (fixed, W0a item 28)**. Full-route-group spike — W6b/W7b1 обязан измерить UI + domain; если не сходится — route-list cut/lazy module/route-group split; молчаливое повышение запрещено.
14. **Auth-edge topology (rev 20.1/20.2).** Rust shell front-door + Next.js upstream `UpstreamContext`; `UpstreamContext` — KMS-backed key ring, `kid`, multi-instance/rotation/revoke; hop/TTFB бюджет; **две proxy-only топологии — callback/shell-prefetch; прямой `Next.js → flora-api` запрещён**; тест — Next.js не ставит cookies/CSP/CSRF и не ходит в `flora-api`. Без этого W7a не стартует.
15. **No-JS auth (rev 20.1).** Auth Gov-формы без wasm требуют proactive refresh до forwarding POST; upstream 401 после мутации не replay-ится; refresh failure — `401`/`303` login.

## 6. Non-goals

- Web canvas-острова и FGCE на web.
- Второй client runtime/wasm-модуль на странице.
- Второй browser auth edge в production.
- Server-side session store.
- Mobile native UI — отдельный [`ADR-22`](../adr/adr_22_platform_ui_substrates.md) (Kotlin/Compose + Swift/SwiftUI + Rust core; ADR-19 superseded).
- Замена Desktop Track B.

## 7. Links

| Тема | Документ |
| --- | --- |
| Committed target rev 20.6 | [`next_architecture.md`](../../next_architecture.md) |
| Product decision — Rust web UI | [`ADR-18`](../adr/adr_18_rust_web_ui_committed.md) |
| Mobile native UI | [`ADR-22`](../adr/adr_22_platform_ui_substrates.md) |
| Desktop Track B | [`desktop_track.md`](desktop_track.md) |
| Волны/проверки/риски | [`transition.md`](transition.md) |
| Статусы | [`status_matrix.md`](status_matrix.md) |
| Оценки | [`estimates.md`](estimates.md) |
| Бюджеты | [`budgets.md`](../perf/budgets.md) |
| Web substrate ADR | [`ADR-01`](../adr/adr_01_web_substrate.md) |
| Target ADR | [`ADR-16`](../adr/adr_16_target_v14_stage1_product.md) |
