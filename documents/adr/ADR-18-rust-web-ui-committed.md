# ADR-18 — Rust web UI committed: Web/Gov без TS/React UI

- Статус: `accepted`
- Дата: 2026-11-11
- Владелец: архитектор экосистемы совместно с владельцем Web
- Amends (частично): [`ADR-01`](ADR-01-web-substrate.md) (Rust DOM committed), [`ADR-11`](ADR-11-stage2-pilot.md) (G1/G2 — quality gates, не commit gates), [`ADR-16`](ADR-16-target-v14-stage1-product.md) (Stage 2B committed)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §0, §2, §7.1, §8, §10; [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md); [`transition.md`](../plan/transition.md); [`estimates.md`](../plan/estimates.md)

> **Rev 21 note (2026-11-14):** Web Leptos committed сохраняется. Mobile UI substrate — native Kotlin/Compose + Swift/SwiftUI + Rust core ([`ADR-22`](ADR-22-platform-ui-substrates.md)); ADR-19 superseded. Этот ADR описывает только web; Mobile в нём не коммитится.

## Контекст

Продуктовое решение: **Web/Gov UI пишется на Rust**. TS/React UI уходит; JavaScript остаётся только тонким слоем клея — загрузчик wasm, Service Worker, браузерные адаптеры и tooling. Это возвращает исходную амбицию «целиком Rust» и снимает развилку «Rust-домен + временный TS UI».

Ограничения, которые решение не отменяет:

- Браузер исполняет HTML/CSS/JS; Rust UI компилируется в wasm и управляет DOM через `web-sys`/`wasm-bindgen`. «Ноль JavaScript» невозможно; цель — **ноль hand-written TS/React UI** и минимальный JS-клей.
- a11y, IME, text editing, SEO, find-in-page и zoom остаются браузерными обязательствами; Rust UI должен их воспроизвести, а не потерять.
- FSCP wire, публичный HTTP, FGCE и Desktop Track B не меняются. Mobile UI — [`ADR-19`](ADR-19-rust-mobile-ui.md): Rust UI + native core; Kotlin/Swift — host-glue.
- Stage 2A (Rust-домен за TS UI) остаётся переходным шагом; TS UI живёт только до per-route cutover.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить Stage 2A: Rust-домен + TS/React UI | Дешевле и быстрее; зрелая React-экосистема | Не выполняет продуктовое требование «Rust UI»; TS/React остаётся |
| B. Rust UI committed: Leptos/Dioxus + axum SSR/hydration; JS — только glue | Один язык UI и домена; общий Rust-тулинг; нет TS/React UI | Дороже; a11y/IME/design system/forms/router/i18n нужно строить; оценка full web 83–131 инж.-нед. без W2d |
| C. Гибрид: Rust UI для части маршрутов, TS/React для остальных | Постепенный переход | Два UI-стека, два design system, двойной a11y/IME-контур; нарушает цель «целиком Rust» |

Принимается **вариант B**.

## Решение

1. **Web/Gov UI — Rust.** SSR/hydration — Rust shell на `apps/_shared/server` (axum); клиентский UI — Rust-фреймворк, компилируемый в wasm; артефакт route group собирает `apps/Web/wasm-entry` / `apps/Gov/wasm-entry` — единственный `cdylib`. UI и клиентский домен компилируются в **один** wasm-артефакт route group.
   - **Rev 21.2 errata:** «route group» включает shell (non-chat) и messaging origin (`chat`) как отдельные route groups/артефакты; один `cdylib` — на route group. `wasm-entry` messaging origin — отдельный deployment entry, авторизованный ADR-10/W7b2a2.
2. **Framework.** Основной кандидат — **Leptos**; Dioxus — fallback, если spike докажет, что Leptos не закрывает forms/router/i18n/a11y/design system/hot reload/SSR-hydration. Оба варианта — Rust; возврат к TS/React UI запрещён без superseding ADR.
3. **TS/React UI удаляется.** `apps/Web`/`apps/Gov` не содержат hand-written TS/React UI для committed route list. TS остаётся только в generated wasm-bindgen bindings, JS-загрузчике, Service Worker, браузерных адаптерах, тестах и tooling. JS-клей — бюджет `documents/perf/budgets.md`.
4. **Stage 2B — committed.** `W7a` → `W7b1-ssr` (G1) → `W7b1-hydrated` (G2) → `W7b2a/W7b2b`–`W8` → `W7c`. G1/G2 — **quality gates**: провал означает remediation (framework, design system, hydration, budgets), а не возврат к TS UI. Stop возможен только по новому ADR, меняющему продукт.
5. **Design system — critical path.** `flora-ui` + `flora-tokens` + `design/*.json` SoT строятся до расширения route groups; W6b начинает до `W7b1-ssr` и завершается до `W7b2a`. React/CSS design system остаётся только как визуальный reference, не как runtime.
6. **Auth edge.** Rust shell становится единственной browser auth edge; Next.js shell удаляется per-route после паритета; production dual-run auth запрещён. `bff-contract` parity сохраняется.
7. **Route migration.** Next.js и Rust shell сосуществуют только на время per-route cutover; каждый маршрут имеет parity-тест, shadow-сравнение и sunset. После `W7c` Next.js shell удалён; `W8` закрывает Gov.
8. **Mobile — Rust UI committed (ADR-19).** Этот ADR покрывает **web/Gov**. Mobile UI — Rust по [`ADR-19`](ADR-19-rust-mobile-ui.md): Rust UI в system WebView + native Rust core; Kotlin/Swift — только тонкий host-glue. ADR-19 заменяет native-UI часть ADR-02; FFI event/command model сохраняется.
9. **Оценка.** Full web без W2d — **83–131 инж.-нед.**; с chat/W2d — **93–147**. Stage 2A — 22–35; Stage 2B — 57–90; Stage 1 — 4–6. Числа — только [`estimates.md`](../plan/estimates.md). Это в 2–3 раза дороже Stage 2A; решение принимается с этой ценой.
10. **Status.** ADR-18 — `accepted`; ADR-16 rev 19, ADR-01 и ADR-11 читаются вместе с ним. Stage 2B больше не `conditional`; `committed` для Stage 2B закреплён этим ADR.

## Последствия

- Цель (a) «0 hand-written production TS в `apps/Web`/`apps/Gov`» становится committed для committed route list; chat входит только при committed W2d.
- `flora-client-web` остаётся wasm-bindgen-библиотекой; UI-код живёт в `apps/Web/view`/`apps/Gov/view` и `flora-ui`, а не в `flora-client-web`.
- `apps/_shared/server` (axum) и `apps/_shared/ui` (`flora-ui`) входят в committed path; `libs/view-id`/`render-contracts` — тоже.
- Next.js/React UI — transitional; его удаление входит в `W7c`/`W8`, а не в «после когда-нибудь».
- Появляется обязательный framework/design-system spike; его провал ведёт к смене Rust-фреймворка/дизайн-подхода, не к TS UI.
- Оценка программы растёт до 83–131 инж.-нед. (web без W2d); это осознанная цена full-Rust UI.
- Mobile UI — Rust (ADR-19); native shell — только glue; «целиком Rust» на Mobile закрыт отдельным ADR.

## Примечание rev 20.1 (review closure)

Это уточнение, а не новое продуктовое решение. Stage 2B auth edge: Rust shell — front-door; Next.js — upstream renderer с signed `UpstreamContext` (без токенов), без cookies/CSP/CSRF и только через `/_internal/upstream/*`; production dual-run auth запрещён. W7c удаляет Next.js только для committed non-chat routes; chat residual без W2d фиксируется в closure. **[Историческая норма rev 20.1; product decision 2026-11-12: W7c удаляет Next.js для полного committed route list, включая chat, — см. Rev 20.4 errata.]** Production `wasm-entry` экспортирует только entry facade; domain exports feature-gated. Детали — [`next-architecture.md`](../../next-architecture.md) §0.5, [`ADR-20`](ADR-20-pre-execution-closure.md) addendum, [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md).

## Пересмотр

Триггеры: framework spike; G1/G2; изменение оценки > 30%; Design system не покрывает committed route list; a11y/IME regression; Mobile UI — [`ADR-19`](ADR-19-rust-mobile-ui.md). Пересмотр — W0a, после G2 и перед W7c.

## Rev 20.4 errata (product decision 2026-11-12)

- **Chat включён в committed route list:** W2d committed; `/messages` — Rust UI W7b2a; residual отсутствует; удаление Next.js — для полного committed route list.
- **Framework:** Leptos — product preference; Dioxus — только hard fail 2+ gates + explicit user decision; п.2 «fallback» читается с этим ограничением.
- **Оценка:** full web+Mobile 143–227; источник — [`estimates.md`](../plan/estimates.md).
- Детали — [`next-architecture.md`](../../next-architecture.md) §0.6.
