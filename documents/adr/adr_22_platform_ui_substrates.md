# ADR-22 — Platform UI substrates: Leptos web, native Mobile, Desktop reserved

- Статус: `accepted`
- Дата: 2026-11-14
- Владелец: архитектор экосистемы совместно с владельцами Web/Mobile
- Amends (частично): [`ADR-00`](adr_00_program_premise.md) (UI substrate), [`ADR-02`](adr_02_mobile_ui.md) (Mobile UI substrate; FFI model retained), [`ADR-16`](adr_16_target_v14_stage1_product.md) (target rev 21 boundary), [`ADR-20`](adr_20_pre_execution_closure.md) (Mobile IPC/UI substrate)
- Related: [`ADR-18`](adr_18_rust_web_ui_committed.md) (Web Leptos remains committed)
- Supersedes: [`ADR-19`](adr_19_rust_mobile_ui.md) (Mobile Rust UI in WebView); [`ADR-17`](adr_17_desktop_product_start.md) (Desktop product start — deferred/reserved)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §1, §2, §5, §7, §8.1, §10, §13; [`transition.md`](../plan/transition.md) §11; [`estimates.md`](../plan/estimates.md); [`status_matrix.md`](../plan/status_matrix.md); [`apps/mobile/AGENTS.md`](../../apps/mobile/AGENTS.md)

## Контекст

Product decision 2026-11-14 фиксирует языковую цель: **core везде Rust; Web/Gov — Rust UI; Mobile — native UI; Desktop — не разрабатывается.** Предыдущий target rev 20.6 делал Mobile UI Rust в system WebView (ADR-19) и объявлял Desktop продуктом (ADR-17). Это дало один UI-кодбейз на web/mobile, но ценой мобильного startup/INP/памяти и WebView-поверхности. Продуктовый приоритет смещён: мобильный UX и нативная доступность важнее переиспользования Rust UI на Mobile; Desktop не должен забирать ёмкость у web/mobile.

Ограничения:

- Web остаётся браузером: XSS/CSP/SSR/SEO/a11y — обязательства; Leptos — committed (ADR-18).
- Mobile обязан сохранить a11y, IME, text editing, жесты, камеру, пуши, аудио, файлы, secure storage, фоновые задачи, store review.
- Rust core — единственный владелец auth/session/fscp/state/secrets; UI не получает токены/ключи.
- Mobile UI↔core — типизированный FFI/bridge, генерируемые DTO; WebView/Tauri UI не используются.
- Desktop не разрабатывается; архитектурные швы (FGCE/FGT/FGUI/`view-id`/`render-contracts`/`ui-contracts`) сохраняются для future ADR.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Rust UI везде (Leptos web + WebView Mobile + FGCE Desktop) | Один UI-кодбейз web/mobile; 0 TS; максимум переиспользования | Худший mobile startup/INP/память; WebView/XSS-поверхность; Tauri 2 Mobile незрелый; Desktop забирает ёмкость |
| B. Leptos web + native Mobile + FGCE Desktop | Лучший UX на каждой платформе; 0 TS; Rust core общий | Три UI-кодбейза; Desktop — multi-year research-bet; высокая стоимость |
| C. Leptos web + native Mobile + Desktop reserved | Лучший mobile UX; web — Rust; 0 TS; Desktop не блокирует; 2 UI-платформы | Два mobile UI-кодбейза; design-system duplication; FFI-шов |
| D. Next.js web + RN/Expo Mobile + Desktop reserved | Зрелые стеки; быстрый выход; 2 языка | TS остаётся; мобильный perf ниже native; цель «0 TS» не выполнена |

Принимается **вариант C**.

## Решение

1. **Web/Gov — Leptos (Rust).** ADR-18 сохраняется: Rust DOM/SSR/hydration, `wasm-entry`, `flora-ui`/`flora-tokens`, JS — только glue. Next.js/React — transitional до per-route cutover `W7c`/`W8`.
2. **Mobile — native UI.** Android — Kotlin/Compose; iOS — Swift/SwiftUI. `apps/mobile/android`/`ios` — UI-экраны; `apps/mobile/host` — Kotlin/Swift host glue (lifecycle, permissions, camera, push, audio, files, secure storage, background, packaging); `apps/mobile/modules` — native modules. WebView/Tauri UI не используются.
3. **Mobile core — Rust.** `flora-client`, `fscp-client`, `flora-client-fscp-state`, `flora-client-chat`, `flora-client-native`, `flora-client-ffi` — единственный владелец auth/session/fscp/state/secrets. UI не получает токены/ключи/raw state.
4. **Mobile bridge — один контракт.** SoT — `artifacts/contracts/bridge`; transport — FFI (`flora-client-ffi`, C ABI/JNI/Swift); generated Rust/Kotlin/Swift/TS DTO; `flora-client-bridge-contracts`; command/event/cancel/backpressure; `bridge_abi_version`/`ui_build_id`; второй UI↔core contract запрещён. `flora-client-host` удаляется; его роль выполняют native UI + FFI + generated DTO.
5. **Desktop — не разрабатывается.** Reserved shell-имена: `apps/social_desktop` и `apps/gov_desktop` (README-only); код, Desktop-волны и Desktop-крейты не создаются. FGCE/FGT/FGUI/`ui-driver`/`fgce-adapter`/`text-adapter`/`canvas-ui`/`flora-ui-contracts` остаются future-reference; запуск — только new ADR after `W7c`/`W9e` с named-сценарием, ёмкостью и отдельными оценками.
6. **0 TS.** TS/React UI уходит; Kotlin/Swift UI — target Mobile, не residual. TS остаётся только generated bindings, JS loader/SW/browser adapters, tests, tooling. `products/fscp/ts` removed at `W2c1b`; `@flora/client-core`/`packages/flora_design` — `W9e`.
7. **W9 re-scope.** `W9a` core/FFI + bridge + native shell skeleton → `W9b` native modules → `W9c1` auth/tabs (M1) → `W9c2` messages → `W9c3` feed/profile/settings (M2) → `W9d` cutover/Expo removal → `W9e` TS removal.
8. **Гейты.** M1/M2 — native device a11y/IME/performance/store; G1/G2 — web Leptos SSR/hydration/a11y/IME/SEO; capped remediation ≤2 цикла; смена UI-субстрата — только superseding ADR.

## Последствия

- Mobile UI — два кодбейза (Kotlin + Swift); design tokens общие через `flora-tokens`, компоненты — нативные. `flora-ui` — web-only.
- `flora-client-ffi` становится UI path; его ABI должен быть UI-grade (command/event/cancel/backpressure/threading); FFI — не только background.
- `flora-client-host`, `apps/mobile/view`, `apps/mobile/wasm-entry` удаляются из target.
- WebView threat model для Mobile заменяется native mobile security: OS keystore/secure enclave, app sandbox, deep link/intent validation, markdown sanitizer, FFI payload validation, no secrets in UI, wipe on logout.
- Desktop перестаёт быть committed продуктом; ADR-17 deferred; `desktop_track.md` — future-reference; reserved shells — `apps/social_desktop` + `apps/gov_desktop`; `W3/W4/W5a/W5b/W6` не планируются.
- Оценки Mobile требуют rebaseline (native ×2); числа — только `estimates.md`.
- Документы `status-matrix`, `target-summary`, `transition`, `estimates`, `apps/mobile/AGENTS.md` синхронизируются с rev 21.

## Rev 21.3 errata (2026-11-15)

- `W2c1b` — aggregate label: `W2c1b-security` (non-chat; after fallback window, not gated on `W7b2a2`) + `W2c1b-chat` (30-day canary + chat TS removal after `W7b2a2`). `products/fscp/ts` removal belongs to `W2c1b-security`; chat TS/`@flora/client-core` FSCP subpath uses `flora-client-web` `fscp` profile until W9d. Scope/decision unchanged.

## Пересмотр

Триггеры: M1/M2 fail по a11y/IME/performance/store; стоимость native ×2 > оценки в 1.3×; Web Leptos fail G1/G2; появление зрелого Rust-native UI с a11y/IME; возврат Desktop как приоритета; изменение продуктового требования «0 TS». Пересмотр — после M1 и после G2; смена Mobile UI на WebView или Desktop-старт — только superseding ADR.
