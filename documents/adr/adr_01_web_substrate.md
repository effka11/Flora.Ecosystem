# ADR-01 — Web substrate: DOM-first, Rust UI committed, Leptos primary

- Статус: `accepted`
- Дата: 2026-11-10 (rev 18 — 2026-11-11)
- Владелец: владелец Web
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §3, §7.2, §12.1; [`ADR-08`](adr_08_stage2_scope.md), [`ADR-11`](adr_11_stage2_pilot.md), [`ADR-18`](adr_18_rust_web_ui_committed.md)

## Контекст

`apps/web` — 71 221 строк TS/TSX без тестов (74 490 всего, срез 2026-11-10); `apps/gov` — 4 947 без тестов (6 109 всего). Веб несёт текст, формы, навигацию, чат, профили, SEO, IME и a11y. Canvas-only потребовал бы собственных a11y, IME, selection, scrollbars, zoom, find-in-page и дал бы пустой HTML для SEO; FGCE не поддерживает частичную перерисовку, градиенты и `backdrop-filter`.

Next.js/React UI — переходный слой Stage 1/2A. [`ADR-18`](adr_18_rust_web_ui_committed.md) делает Rust UI **committed** для Web/Gov; Next.js удаляется per-route до `W7c`/`W8`. Framework: Leptos — основной кандидат, Dioxus — fallback, если spike докажет непригодность Leptos. Оба варианта — Rust; возврат к TS/React UI запрещён без superseding ADR.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. DOM-first: Rust SSR + DOM; web canvas islands excluded (ADR-14/16) | Текст/формы/SEO/a11y/IME — браузер; один язык для view-layer; постепенный cutover | Rust-тулинг UI дороже React; нужен framework spike |
| B. Canvas-only | Единый растр, детерминизм | a11y/IME/SEO/зум/find-in-page заново; FGCE не для текста; пустой HTML |
| C. Гибрид DOM + canvas-острова без ограничения на текст | Гибкость | Два источника текста/a11y; DOM-зеркало и IME усложняются |

## Решение

Принимается **вариант A**.

- Несущий слой — DOM; Rust управляет DOM через `web-sys`/`wasm-bindgen`; SSR + hydration.
- Web-target не содержит FGCE-островов (ADR-14/16): превью композера и коллажи — DOM/CSS; музыкальная визуализация — DOM/SVG. FGCE/Track B — Desktop product (announced, ADR-17); web-target не содержит.
- Возврат canvas-острова — только новый ADR с named сценарием, `InteractionMap` и полным a11y-набором.
- **Rust UI committed (ADR-18):** Web/Gov UI — Rust; TS/React UI удаляется per-route. JS — только загрузчик wasm, Service Worker, браузерные адаптеры и tooling.
- **Framework:** Leptos — основной кандидат; Dioxus — fallback, если W0a-spike докажет, что Leptos не закрывает forms/router/i18n/a11y/design system/hot reload/SSR-hydration. Оба варианта — Rust.
- **G1/G2 — quality gates:** метрики не хуже baseline + 10%; провал ведёт к remediation (framework/design system/hydration/budgets), а не к возврату TS UI.

## Последствия

- Track A (DOM) и Track B (canvas) разведены; Track B не импортирует Track A и наоборот.
- `apps/_shared/ui` содержит `flora-ui`; композиция страницы — в `apps/web/view`/`apps/gov/view`; отдельного `flora-web` нет (ADR-15).
- Next.js — transitional fallback до `W7c`/`W8`; после паритета маршрут удаляется из Next.js. Возврат к TS/React UI — только superseding ADR.
- `flora-ui` + `flora-tokens` + `design/*.json` — critical path; W6b начинает до `W7b1-ssr` и завершается до `W7b2a`.
- DOM-зеркало web-острова не вводится; `InteractionMap`/Track B — Desktop product (ADR-17); web-target не содержит.
- Canvas-only отклонён; возврат к нему — новый ADR.

## Пересмотр

Триггеры: W0a-spike; W7b1 go/no-go; изменение browser matrix; появление committed canvas-продукта. Пересмотр — после W7b1.

## Примечание ревизии 14

[`ADR-16`](adr_16_target_v14_stage1_product.md) (`proposed`) фиксирует wasm composition: UI (Leptos/Dioxus) и клиентский домен компилируются в один route-group артефакт; `flora-client-web` — библиотека, не отдельный wasm-entry. Framework spike обязан измерить UI+client wasm и доказать CSP style nonce/hash-совместимость до G1.

## Примечание ревизии 17

Rev 17 временно делал Stage 2B conditional, сохраняя TS/React UI в committed target.

## Примечание ревизии 18

[`ADR-18`](adr_18_rust_web_ui_committed.md) отменяет conditional-статус: Rust UI на Web/Gov — **committed**, Next.js/React UI — transitional до `W7c`/`W8`. `flora-client-web` остаётся wasm-bindgen-библиотекой; UI-код живёт в `apps/social_web`/`apps/gov_web` view-layer + `flora-ui` (current: `apps/web`/`apps/gov` до `W6c`/P6-0, ADR-25); `wasm-entry` — `cdylib` на route group (shell и messaging — отдельные). G1/G2 — quality gates. Детали — [`next_architecture.md`](../../next_architecture.md), [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md).

## Rev 20.4 errata (product decision 2026-11-12)

Leptos — **product preference**; Dioxus — только hard fail 2+ gates + explicit user decision, не автоматический fallback. Возврат к TS/React UI — только superseding ADR.
