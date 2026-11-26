# ADR-04 — Design SoT: JSON data → generated Rust/TS/CSS

- Статус: `accepted` (content, 2026-11-26; named sign-off waived by user directive — signatures not required)
- Дата: 2026-11-10
- Владелец: владелец дизайна
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §7.4, §7.5, W6b; [`documents/design/flora_grid.md`](../design/flora_grid.md), [`documents/design/color_reference.md`](../design/color_reference.md)

## Контекст

Сетка и цвета живут в трёх языках: CSS vars (`apps/web/app/globals.css`), TS (`flora_theme_tokens.ts`, `packages/flora_design`) и Rust (`flora-ui`/`canvas-ui`). Ручное дублирование уже приводит к расхождениям; hex/px в компонентах запрещены правилами репозитория. Нужен машинный SoT, из которого генерируются все три представления.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. TS-код — SoT | Привычно | CSS/Rust генерируются из TS; runtime-зависимость; дубли |
| B. CSS vars — SoT | Браузерный стандарт | Rust/TS парсят CSS; нет типов; сложно валидировать |
| C. JSON-данные — SoT | Один источник; генерация Rust/TS/CSS; parity-тест на генерируемом | Нужен генератор `flora-tokens` и design-пайплайн |

## Решение

Принимается **вариант C**.

- `design/grid.json` + `design/colors.json` — SoT сетки и цвета.
- `flora-tokens` генерирует Rust-константы, TS-типы и CSS vars из одного источника.
- `flora-ui` и `canvas-ui` потребляют Rust; `packages/flora_design` — тонкая обёртка над JSON, удаляется в W9e.
- Parity-тест CSS ↔ Rust ↔ TS проверяет только генерируемое; ручное дублирование сетки/цвета в трёх языках запрещено.
- W6b: порт `sPx`/шаблонов в `flora-ui`, component/snapshot-тесты, grid snapshot-тесты.

## Последствия

- Дизайн-изменение — изменение JSON + регенерация; код-ревью видит источник, а не три копии.
- `floraThemeTokens` генерируется; ручной hex/px в компонентах запрещён.
- `documents/design/{flora-grid,color-reference}.md` обновляются под JSON-SoT.
- W9e удаляет `packages/flora_design`; Node остаётся только для tooling.

## Пересмотр

Триггеры: W6b parity-тест; новый токен/тема; расхождение CSS ↔ Rust ↔ TS; старт W6b. Пересмотр — до W6b.
