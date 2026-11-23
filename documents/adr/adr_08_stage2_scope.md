# ADR-08 — Stage 2 committed scope: Track A + web islands; canvas conditional

- Статус: accepted
- Дата: 2026-11-10
- Владелец: архитектор экосистемы совместно с владельцами Web и Mobile
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §7, §11; [`ADR-00`](adr_00_program_premise.md)

## Контекст

ADR-00 принял двухстадийную программу: Stage 1 — Rust-домен при TS-UI; Stage 2 — Rust-UI по гейту. Stage 2 оценён в 120–190 инженер-недель, но не имеет named продукта для Desktop, FGT и кастомных canvas-поверхностей Mobile. При этом W3/W5a/W5b1 (FGCE-острова, FGUI, motion/fx) уже имеют web-потребителя в W7b2, а W9e (полное удаление TS) зависит от W9d (Mobile cutover).

Без фиксации committed scope программа либо платит за несуществующий продукт, либо обещает «TS → 0», не имея права удалить Mobile-остаток.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Полный Stage 2 сейчас | Один язык во всех слоях | 120–190 инженер-недель без продукта для canvas/Desktop/Mobile; риск остановки на полпути |
| B. Track A + shell + web islands committed; canvas/Desktop/Mobile conditional | Закрывает web/Gov и острова; сохраняет опцию Mobile; измеримый stop/go | Mobile остаётся TS до отдельного решения; W9e полный откладывается |
| C. Остановиться на Stage 1 | Минимальная стоимость | Web/Gov остаются на TS; shell и острова не появляются |

## Решение

Принимается **вариант B**.

**Committed Stage 2:**

- Track A + shell: W6b (design SoT), W7a (Rust shell Web), W7b1–W7c (DOM Web), W8 (Gov).
- Minimum Track B для web-островов: W3 (FGCE-остров), W5a (FGUI), W5b1 (motion/fx), необходимые W7b2.
- Удаление Web/Gov TS-остатка после W7c/W8: `apps/web/lib/**`, Next.js-шелл Web/Gov, `apps/web/lib/fscp`, `*Api.ts`, `session_store.ts`, `flora_api_proxy.ts`.

**Conditional до named продукта:**

- W4 (FGT), W5b2 (canvas a11y), W6 (Desktop), W9a–W9d (Mobile UI/FFI/cutover).
- Полный W9e (allowlist zero, удаление `@flora/client-core`, `products/fscp/ts`, `products/frc/ts`, `products/fgce/bindings/ts`, `packages/flora_design`) — только после W9d. Без Mobile cutover allowlist сохраняет `apps/mobile` и Mobile-потребителей `@flora/client-core`; цель «TS → 0» остаётся staged.

**Гейты не снимаются:** ADR-00, W0a-spike, W7b1 go/no-go и W7c stop/go остаются в силе. ADR-08 фиксирует объём, а не отменяет гейт.

## Последствия

- Stage 1 known 31–48 инженер-недель; committed Stage 2 — W7a–W7c, W8, W3/W5a/W5b1; conditional — W4/W5b2/W6/W9a–W9d.

## Примечание ADR-19

[`ADR-19`](adr_19_rust_mobile_ui.md) переводит Mobile UI в **Rust committed**: W9a–W9e, Rust UI в system WebView + native Rust core, Kotlin/Swift — thin host-glue; M1/M2 — quality gates. Mobile-conditional boundary этого ADR — amended; W4/W5b2 остаются conditional. FFI event/command model сохранён.
- Программа может остановиться на W7c/W8: Web/Gov на Rust, Mobile на TS; это успешный исход, а не половина миграции.
- `next_architecture.md` §11 помечает committed/conditional явно; W9e DoD зависит от W9d.
- Оценка полного перехода 151–238 инженер-недель сохраняется как верхняя граница, а не как обязательство.

## Пересмотр

Триггеры: named canvas/Desktop/Mobile продукт; W7b1 go/no-go; W7c stop/go; изменение оценки > 30%; отказ от Mobile cutover.

## Rev 20.4 errata (product decision 2026-11-12)

- **Stage 2A — full committed:** `W1a+W1b+W2c1a` + `W2a2+W2b2+W2c2`; `W2c1b` — Stage 2B cleanup after `W7b2a2`; Stage 2A не сворачивается в per-route Stage 2B.
- **W2d/chat — committed:** `flora-client-chat` + `chat` profile входят в committed route list; W9c2/W7b2a committed.
- `products/fscp/ts` — W2c1b; `@flora/client-core`/`packages/flora_design` — W9e; residual отсутствует.
- Детали — [`next_architecture.md`](../../next_architecture.md) §0.6.
