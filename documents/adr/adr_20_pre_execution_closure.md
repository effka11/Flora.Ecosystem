# ADR-20 — Pre-execution closure: artifacts, Mobile IPC, gates, migration, security

- Статус: `accepted` (2026-11-12, W0a; user directive; record — [`w0a_decision_record.md`](../plan/w0a_decision_record.md))
- Дата: 2026-11-11
- Владелец: архитектор экосистемы совместно с владельцами Web, Mobile, безопасности и perf
- Amends (частично): [`ADR-16`](adr_16_target_v14_stage1_product.md) (target rev 20), [`ADR-18`](adr_18_rust_web_ui_committed.md) (Stage 2B), [`ADR-19`](adr_19_rust_mobile_ui.md) (Mobile), [`ADR-09`](adr_09_stage1_scope.md)/[`ADR-11`](adr_11_stage2_pilot.md)/[`ADR-14`](adr_14_web_single_substrate.md) (gates/scope)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0.3, §5, §7.1–7.2, §8.1–8.3, §9.2, §10.1, §12–13; [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md) §1.1; [`transition.md`](../plan/transition.md) §11; [`budgets.md`](../perf/budgets.md); [`estimates.md`](../plan/estimates.md); [`status_matrix.md`](../plan/status_matrix.md); [`pre_execution_decisions.md`](../plan/pre_execution_decisions.md); [`committed_routes.md`](../plan/committed_routes.md)

> **Rev 21 note (2026-11-14):** Mobile IPC/WebView items этого ADR заменены [`ADR-22`](adr_22_platform_ui_substrates.md): Mobile UI — native Kotlin/Compose + Swift/SwiftUI, Rust core через `flora-client-ffi`; один FFI/bridge contract; WebView/Tauri UI отсутствуют. Остальные гейты ADR-20 (artifact, a11y/IME/SEO, legacy migration, media signing, no-JS/SSR, capped remediation, execution premise) сохраняются.

## Контекст

Независимое ревью target rev 20 (2026-11-11) подтвердило сильные стороны дизайна — границы, contracts-layer, I/O-free FSCP FSM, envelope/key rotation, CSP/cookie/CSRF, FFI hardening — и выявило разрывы, которые блокируют **исполнение**, а не проектирование:

1. committed target — 143–227 FTE-недель (W2d/chat committed); в репозитории нет клиентских Rust-крейтов, а `apps/web` содержит ~61k строк non-test TS/TSX. Реализация — ИИ-агентами; узкое место — ревью/верификация, а не набор кода.
2. «Committed + remediation only» не имеет предела: G1/G2/M1/M2 могут превратиться в бесконечный цикл.
3. a11y/IME/SEO — самые тяжёлые обязательства Rust UI — не входят в G1/G2; гейты измеряют только perf.
4. Mobile имеет три описанных канала UI → core (Tauri IPC, wasm-bindgen bridge, C FFI) без явного выбора; нет version handshake для OTA.
5. Миграция существующего TS ratchet/session state в `ClientStateEnvelope` не специфицирована; возможна потеря истории.
6. WebView threat model (origin, navigation, CSP, file access, bridge capabilities) не описан.
7. Нет no-JS SSR для Gov/public и не зафиксирован режим SSR data-loading (buffered vs streaming) вместе с `ClientCacheSnapshot`.
8. Артефактная модель противоречива: «один client-domain артефакт на приложение» против route-group matrix.
9. Status drift и дублирование правил в 894-строчном документе снижают доверие к нормативной карте.

Этот ADR закрывает перечисленные разрывы **до** W0a/W0b. Он не меняет committed scope Stage 2A/2B/Mobile и не отменяет ADR-18/19; он делает их исполнение проверяемым.

## Решение

### 1. Execution premise

- Реализация — **ИИ-агентами**; **скорость не приоритет**. Оценки — единицы сложности и проверки (FTE-недели), не календарные обещания. Committed target: **143–227** FTE-недель (±2×); Stage 1 + Stage 2A — **26–41**; Stage 2B — **57–90**; Mobile — **50–80**; web — **93–147** (W2d committed). Источник — [`estimates.md`](../plan/estimates.md).
- W0a фиксирует **execution plan**: agent waves, владельца ревью, verification budget и context budget на волну; committed scope или сокращённый route list. **W0b не стартует без этой записи.**
- Один агент без независимого review не допускается для crypto/security-путей; review — обязательный ресурс, а не опция. Скорость не оправдывает сокращение verification: fuzzing/differential/SR/IME/security review не урезаются ради даты; verification budget фиксируется до старта волны.
- Первая ценность — Stage 1 + Stage 2A (Rust fscp/contracts/auth/session/storage за переходным TS UI), а не Stage 2B/Mobile. Committed route list — Tier 1 [`committed_routes.md`](../plan/committed_routes.md).

### 2. Artifact model

- **Один wasm-артефакт на route group**, не «на приложение».
- Stage 2A: client-domain артефакт route group (`core` или `core+fscp`; `chat` — только W2d). Приложение может собрать несколько route-group артефактов, но страница грузит **ровно один**.
- Stage 2B: один `wasm-entry` route group (Rust UI + client domain); `flora-client-web` остаётся библиотекой.
- **Production `wasm-entry` exports only the entry facade** (`entry_abi_version`, `start`, `hydrate`, `on_sw_message`, `on_browser_event`); domain API wasm-bindgen exports — feature-gated и **исключены** из production `wasm-entry`; generated bindings остаются для JS-клея и тестов. Mobile `flora-client-host` — entry contract Mobile, не web-entry; на него web-правило не распространяется.
- Cross-route transfer — отдельный бюджет [`budgets.md`](../perf/budgets.md); второй артефакт на странице запрещён.

### 3. Mobile IPC и version handshake

- **Один UI ↔ core bridge contract.** `artifacts/contracts/bridge` — единственный contract; Tauri command/event — primary transport; custom host — adapter to the same contract; `flora-client-host` — типизированный wasm-bindgen-фасад, не второй contract. Второй UI↔core contract запрещён; второй transport adapter допустим только с bridge schema conformance.
- `flora-client-ffi` — ABI для background/native modules и preview; UI wasm не вызывает его напрямую.
- `bridge_abi_version()` + `ui_build_id` проверяются при старте. Несовместимая пара UI ↔ core не запускается: экран обновления/re-auth, security event. **v1 — bundled-only:** UI wasm и native core в одном app release; server-driven — конфиг/флаги/контент. OTA исполняемого wasm — только отдельным ADR перед W9e, после store policy review и signed rollback.
- Одна command/event schema, generated DTO, bounded queue, backpressure, cancel, `request_id`; payload — DTO, не токены/ключи/FSCP state.

### 4. A11y/IME/SEO gates

Гейты бинарные; perf-бюджеты остаются отдельно в [`budgets.md`](../perf/budgets.md).

| Гейт | Что проверяется | Где |
| --- | --- | --- |
| G1 (SSR) | axe: 0 critical/serious; keyboard-only; screen-reader smoke (NVDA+Firefox/Chrome, VoiceOver+Safari); **SSR output encoding/XSS payloads, raw HTML/`innerHTML` из user content запрещён**; SEO: title/meta/canonical/OG, crawlable links, критический контент не за wasm; no-JS контент | W7b1-ssr |
| G2 (hydrated) | focus management и route transitions; 200% zoom/reflow; reduced motion; IME/RTL: CJK composition, Arabic/Hebrew, dead keys, selection/caret, clipboard, undo/redo, autofill; SEO parity после hydration; **CSP `style-src-attr 'none'` на dynamic list/drag/animation; Trusted Types на hydration/user content** | W7b1-hydrated |
| M1 (Mobile) | device screen reader (VoiceOver/TalkBack), IME, selection/focus, RTL, zoom; **XSS/user-content sanitizer, `innerHTML` ban**; cold start/crash-free | W9c1 |
| M2 (Mobile) | полный committed route list; те же a11y/IME проверки на реальных устройствах; **XSS/user-content sanitizer на полном route list**; store review | W9c2/W9c3/W9d |

- W7b2a/W7b2b–W8 и W9c2 не стартуют без применимого гейта.
- Провал — capped remediation (п. 9), не «молчаливое понижение» и не возврат UI-субстрата.

### 5. State migration

- `W2c1a` импортирует существующий TS FSCP ratchet/session state и key-backup metadata в `ClientStateEnvelope`, если состояние читаемо, и включает минимальный `StateStore`; `W2c2` — hardening/keyring/rotation. Без читаемого состояния — re-unlock + key-backup restore.
- Стратегия: `fscp.session` + `fscp.keyBackup` — **import**; `chat.cache` + `session.meta` — **discard/rebuild**; W2d kinds — **defer/rebuild**. Миграция — в **W2c1a**, пока TS ещё читает legacy.
- Если конкретный `kind` не читается, документированный путь — re-unlock + key-backup restore; **молчаливый reset запрещён**.
- Exit criterion: round-trip, rollback N−1, two-tabs, crash, cross-account/profile swap reject, legacy cleanup; миграция one-time и idempotent; unknown newer version — recovery prompt.
- Тест: после cutover старый TS-клиент не может писать в тот же `kind`; новый клиент читает мигрированное состояние; loss сценарий явно логируется.

### 6. Mobile WebView threat model

- Фиксированный host-provided origin (Tauri custom protocol; точная схема per platform фиксируется в W9a). Remote content в этом origin запрещён; внешние ссылки открываются в system browser; navigation allowlist.
- CSP `default-src 'self'`; file access off; universal file access off; mixed content never.
- Bridge commands capability-scoped; sensitive commands (logout, key export, send-to-unknown, destructive) требуют явного подтверждения; command surface минимален и проходит security review.
- UI wasm не получает токены/ключи/FSCP state. XSS в UI эквивалентен доступному набору bridge-команд, поэтому набор команд — часть threat model, а не деталь реализации.
- CSRF-токен читается wasm по дизайну; при XSS он не является защитой — это часть XSS residual (CSP/Trusted Types/origin isolation), а не отдельный контроль. Для Gov origin-bound токены — отдельным ADR.
- **Media signing key (same capability model):** Ed25519 + `kid` ring; TTL 5 мин private / до 1 ч public; overlap ≥ TTL + browser cache + 60 s skew; для `scope=public` — дополнительно CDN cache; private URL не кэшируется shared CDN; ротация 30–90 дней; emergency revoke; redaction логов/аналитики. HMAC key ring — fallback, если media origin не умеет Ed25519.

### 7. No-JS SSR

- Gov/public routes рендерят контент и отправляют формы без wasm; wasm — enhancement.
- Auth app routes могут требовать wasm после первого paint; при провале загрузки shell отдаёт читаемую ошибку и ссылку на retry, а не пустой экран.
- G1/G2 и W8 включают no-JS проверку; public SEO не зависит от hydration.

### 8. SSR data-loading

- Authenticated app routes — **buffered SSR**: данные загружаются до рендера; `ClientCacheSnapshot` эмитится после загрузки данных и до hydration.
- Public/SEO routes — **streaming opt-in**; на streaming-маршрутах snapshot не эмитится.
- Error boundary на маршрут; ошибка ресурса → client fetch fallback; TTFB/LCP проверяются в G1.
- Режим фиксируется в W7a; изменение — через бюджет/ADR, не «по месту».

### 9. Capped remediation

- G1/G2: не более **2** remediation-циклов; M1/M2: не более **2**. Цикл — фиксированный scope + verification budget; календарный срок не является гейтом.
- После лимита — решение продуктового владельца: сменить framework/design/host, сократить route list или остановить ветку. Открытый «remediation only» запрещён.
- **Acceptance ADR-20:** все gating inputs закрыты; non-gating TODO допускается с owner/date и записью, что W0b от него не зависит. Принятие с open gating TODO запрещено; W0b остаётся заблокированным.
- Решение фиксируется в [`status_matrix.md`](../plan/status_matrix.md) и плане волн; откат к TS/native UI — только superseding ADR.
- Скорость не приоритет: цикл закрывается по verification, а не по дате.

### 10. Framework decision

- W0a spike выбирает **один** framework: **Leptos first**, 2-недельный scope-box с hard gates — [`pre_execution_decisions.md`](../plan/pre_execution_decisions.md) §2; **Dioxus — только при hard fail Leptos**; hard fail обоих — пересмотр продуктового требования отдельным ADR, не третий framework.
- `flora-ui` таргетирует выбранный framework. Framework-agnostic component model требуется только при финансируемом contingency.
- «Leptos primary, Dioxus fallback» закрыто [`ADR-23`](adr_23_framework_contingency.md) (`accepted` 2026-11-15): Leptos — primary; Dioxus — approved contingency, activation only hard fail Leptos + recorded spike decision; не два committed UI.

### 11. Complexity budget

- 1 browser auth edge; 1 UI-субстрат на платформу; 1 UI↔core IPC на платформу (background FFI — отдельный ABI, не UI-путь); 1 wasm-артефакт на route group; максимум 2 одновременных UI-стека на приложение (transitional TS + Rust).
- Новый клиентский крейт/ABI требует named consumer, владельца, тесты и план retirement заменяемого крейта/ABI. W0b фиксирует inventory и бюджет в [`status_matrix.md`](../plan/status_matrix.md).
- `view-id` остаётся отдельным крейтом: это общий identity-контракт Stage 2B и Desktop; слияние с `render-contracts` связало бы Desktop со Stage 2B. Цена — один маленький крейт, принята.
- `apps/_shared` получает **физическое** деление `web`/`desktop` первым коммитом W0b, до новых крейтов; имена крейтов не меняются; `flora-ui` остаётся web/WebView-specific. Маппинг — [`pre_execution_decisions.md`](../plan/pre_execution_decisions.md) §7.

### 12. Document integrity

- Таблица §10.1 и [`status_matrix.md`](../plan/status_matrix.md) генерируются из `tools/architecture.toml` + ADR front matter; CI job `architecture-docs` падает на drift; `validate_architecture_rust.ps1` читает тот же TOML.
- `next_architecture.md` делится на 2-страничный index + linked target docs к W0b; rev-19 остатки, mermaid-ошибки и negated non-goals исправляются сейчас.
- `committed` — только accepted ADR; pre-execution решения этого ADR входят в target после W0a.

### 13. W0a decision record

8 решений W0a зафиксированы в [`pre_execution_decisions.md`](../plan/pre_execution_decisions.md): route list/execution plan, framework, OTA, state migration, media keys, generated tables, `apps/_shared` split, приёмка ADR-20. Route list — [`committed_routes.md`](../plan/committed_routes.md). Реализация — ИИ-агентами; скорость не приоритет; главный ресурс — review/verification.

## Review closure addendum (rev 20.1)

| Тема | Решение |
| --- | --- |
| End-state | W7c удаляет Next.js для полного committed route list, включая `/messages`; Gov — отдельное committed W8; `products/fscp/ts` — W2c1b; `@flora/client-core`/`packages/flora_design` — W9e; residual отсутствует. |
| Auth edge | Rust shell front-door с W7a; Next.js upstream с `UpstreamContext` (`aud=web-upstream`, TTL ≤ 30 s, без токенов) и `/_internal/upstream/*`; no cookies/CSP/CSRF from Next.js. |
| DEK keyring | DEK per `kind`; `ClientStateKeyMeta` per kind; `writes`/limit/state per kind; KEK shared; mixed-kind rotation тест. |
| Contract ownership | `bff-contract` — behavior/policy; `shell-contract` — wire + SSE envelope + `UpstreamContext`; один owner на поле. |
| No-JS auth | Proactive refresh перед любым запросом, включая POST; no replay после upstream 401; CSRF stable per session. |
| CSP/TT | G1/G2 + framework spike: `style-src-attr 'none'` на dynamic UI; TT на hydration/user content; иначе framework/design change. |
| FCS split | W1a — FCS-1 only; ML-KEM/ML-DSA — feature `fcs2`, FCS-2 program. |
| UI budget | Route-group cap 2.0 MB; UI sub-budget W0a; full-route-group spike W6b/W7b1; no silent increase. |
| Logout/isolation/epoch | `bridge:lock/logout`; `flora-api` separate endpoint mandatory; FSCP restore epoch check or re-unlock. |

## Review closure addendum (rev 20.2 + 20.3)

> **Rev 21.2 errata:** CSRF render path superseded — `RenderContext` carries a form-scoped single-use token; session CSRF (`__Host-flora_csrf`) stays in shell and is not passed to Next.js; `UpstreamContext` is read-only. Canonical — [`web_upstream_trust.md`](../security/web_upstream_trust.md).
>
> **Rev 21.3 errata (2026-11-15):** native edge — DPoP (RFC 9449), ES256, per-device key; plain Bearer rejected; mTLS/attestation-as-binding superseded; app attestation — optional issuance-time check. Service identity shell → `flora-api` — short-lived service JWT (EdDSA, KMS `kid`, `aud=flora-api-internal`, TTL ≤5 min). Canonical — W0a record items 40–41; [`token_lifecycle.md`](../security/token_lifecycle.md).

| Тема | Решение |
| --- | --- |
| Goal/W2d | **Product decision 2026-11-12: W2d/chat committed.** W2d — domain-only; production chat surface — W7b2a2; Web `/messages` — Rust UI W7b2a2; Mobile chat — Rust UI W9c2; no dual-stack residual. |
| CSRF vs context | Стабильный `__Host-flora_csrf` отделён от 30-секундного `UpstreamContext`; anonymous Gov/public получает токен от shell до рендера формы; `UpstreamContext.csrf_token` удалён; render path — `RenderContext`. |
| Media signing | **Per media-owning module:** `flora-content` — general media; `flora-messaging` — chat attachments; каждый владеет KMS key/`kid` ring/access check; shared `media-signing-contracts`; media origin — combined public ring by `kid`/`owner_module`; no cross-module delegation; `flora-api` — internal route only; shell ключ не хранит. |
| Native edge | Ingress allow-list — shell only; native — public Bearer + rate-limit/abuse controls; mTLS/app attestation обязательны, если нужен allow-list для native. **[Rev 21.3 errata: binding — DPoP (ES256); см. выше.]** |
| Upstream keyring | `UpstreamContext` — KMS-backed key ring, `kid`, active/retiring, multi-instance, rotation/revoke; private key не покидает KMS/shell. |
| Profile MAC key | `ClientStateKeyMeta.mac_key_id`; KEK rotation re-MAC всех kind; DEK rotation re-MAC своего kind. |
| FSCP epoch contract | server DTO — `flora-messaging-contracts` (owner); generated copy — `flora-client-api-contracts`; server validation — `fscp-core` over primitives, `flora-messaging` maps DTO → primitives; epoch store — `flora-messaging`; маршрут: клиент → shell `/api/fscp/epoch-check` (auth/CSRF/rate-limit; bff/shell route table) → `flora-api` internal route. |
| Bridge schema | SoT — `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift; Rust — generated-крейт `flora-client-bridge-contracts`; `flora-client-host`/`flora-client-ffi` — consumers; schema versioned; hand-written DTO запрещены. |
| Gov Tier 1 | W8 start gate: route list fixed and signed; до этого Gov — announced, не committed-closed. |
| Hop budget | **Callback Next.js → shell selected** (product decision 2026-11-12); shell-prefetch не выбран; прямой `Next.js → flora-api` запрещён; числа — `budgets.md`. |
| FCS-2 scope | FCS-2 — separate program after rev 20; target rev 20 — FCS-1; FCS-2 вне target stack/волн. |
| CSRF render path | `RenderContext { csrf_token, route_scope, request_id }` (`X-Flora-Render-Context`, TTL ≤ 60 s); `UpstreamContext.csrf_token` удалён; CSRF rotates on login/session establishment, stable across access refresh. |
| W0a record | Signed `documents/plan/w0a_decision_record.md`; Web Tier 1 signed; Gov Tier 1 — W8 start gate; W0b entry checklist. |

## Последствия

- Committed scope Stage 2A/2B/Mobile не меняется; меняется **способ проверки**: бинарные гейты, capped remediation, execution plan/review/verification.
- Mobile UI ↔ core сводится к одному bridge contract; Tauri — primary transport, custom host — adapter; `flora-client-ffi` остаётся для background/native modules и preview.
- Появляется version handshake UI ↔ core и OTA-политика; несовместимая пара не запускается.
- Миграция состояния становится exit criterion, а не послесловием; потеря истории исключается тестом.
- a11y/IME/SEO становятся блокирующими гейтами; perf-бюджеты не меняются.
- Артефактная модель становится однозначной: route group, не приложение.
- Документные таблицы генерируются; drift становится CI-ошибкой.

## Пересмотр

Триггеры: W0a execution plan/route-list decision; framework spike; G1/G2/M1/M2; state migration canary; WebView security review; изменение оценки > 30%; OTA policy; появление зрелого Rust-native UI с a11y/IME. Пересмотр — W0a и после каждого гейта; решения фиксируются в [`status_matrix.md`](../plan/status_matrix.md).

## Rev 20.4 errata (product decision 2026-11-12)

- **W2d/chat — committed:** FSCP cutover consumer; `W2c1a` — Stage 2A code SoT + TS fallback (rev 20.6: shadow import; production data — `W2c2`); `W2c1b` — Stage 2B after `W7b2a2` (30-day canary + TS removal); `W9c2` committed; no residual.
- **Media signing — per media-owning module:** `flora-content` — general media; `flora-messaging` — chat attachments; shared `media-signing-contracts`; combined public ring на media origin; no cross-module delegation. Заменяет вариант «один media-owning module, фиксируется W0a».
- **Legacy migration:** `documents/security/legacy_state_migration.md`; `fscp.profile`/`fscp.session`/`fscp.keyBackup`; hard gate `W2c1a`.
- **Baseline/Tier 1:** `documents/perf/baseline_capture.md`; Web Tier 1 approved product owner 2026-11-12; architect/security sign-off — W0a; Gov Tier 1 — W8 start gate.
- **Hop topology:** callback Next.js → shell selected; shell-prefetch не выбран; числа — [`budgets.md`](../perf/budgets.md).
- Детали — [`next_architecture.md`](../../next_architecture.md) §0.6, [`w0a_decision_record.md`](../plan/w0a_decision_record.md).

## Rev 20.5 execution errata (2026-11-12, variant B)

- `W2c1` split: `W2c1a` Stage 2A; `W2c1b` Stage 2B after `W7b2a2`; `W7c` depends on `W2c1b`; product scope не меняется.
- **W2d — domain-only:** production chat surface + messaging origin — `W7b2a2`; W2d не выпускает E2E chat в production; «consumer» в Rev 20.4 читается как domain consumer.
- **`W2c1a` production write gate:** production envelope write/legacy wipe — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; до этого — shadow/parity.
- **`client_state_envelope.md`** — target-normative; W0a acceptance item 20/23 pending named sign-off.

## Rev 20.6 review closure errata (2026-11-12)

- **§5 state migration** читается с `W2c1a` **shadow import**: `<origin>.shadow.v1` + отдельный `StateStore`; production import/envelope write/legacy wipe — только `W2c2` после keyring/meta MAC + `FscpEpochCheck`; shadow не является production source. Product scope не меняется.
- **`profile_id`** — per origin, не per implementation; `ClientStateKeyMeta` canonical MAC включает `account_id`/`profile_id`; cross-account meta swap — fail closed.
- **Native media sign** (`POST /media/sign` на native public listener) и **residual Tier 2/Tier 3 topology** — [`signed_urls.md`](../media/signed_urls.md) §4.1, [`committed_routes.md`](../plan/committed_routes.md), [`next_architecture.md`](../../next_architecture.md) §0.7.
