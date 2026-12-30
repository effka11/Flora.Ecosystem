# design — machine SoT дизайна

`design/*.json` — единственный machine-readable источник сетки и цвета (ADR-04, `documents/plan/implementation_plan.md` P4-1a). Rust/CSS/Kotlin/Swift-представления генерируются из этих файлов; ручное дублирование значений в трёх языках запрещено.

| Файл | Содержимое | Потребители |
| --- | --- | --- |
| [`grid.json`](grid.json) | квант 5/15, web-холст 128×63, масштабы `s`, mobile-пороги, `sPx`-лестница | `libs/flora_tokens` → Rust/CSS; mobile codegen — W9a |
| [`colors.json`](colors.json) | брендовые и служебные токены (Neutral Black + Cold Silver), уровни серебра, палитры тем `dark`/`light`/`flora` (`themes`) | `libs/flora_tokens` → Rust/CSS/Kotlin (`FLORA_THEME_PALETTES`); mobile codegen — W9a |
| `layout/` | размещение по client trellis (ADR-28): `committed_routes.json` (file inventory 22 web / 10 Gov / 47 mobile), `surfaces.json` (surface → layout/`N/A`), `nudges.json` (ledger явных сдвигов рёбер), `<platform>/<surface>.json` (деревья боксов) | `libs/flora_trellis` → validate/resolve/conformance; `libs/flora_tokens` → генерация; `tools/trellis` → CLI |

Правила:

- Значения меняются только здесь; `documents/design/flora_grid.md` и `color_reference.md` описывают закон и условия, но не являются второй таблицей чисел.
- Сгенерированные артефакты — `libs/flora_tokens/generated/`; ручные правки ловит parity/drift-тест (`cargo test -p flora-tokens`).
- Регенерация: `cargo run -p flora-tokens --bin flora-tokens-generate`.
- Палитры тем из `colors.json` (`themes`) генерируются в Kotlin `FloraDesignTokens.FLORA_THEME_PALETTES`; TS-зеркала (`flora_theme_tokens.ts`, `flora_theme.ts`) переходные.
- Для mobile `flora-tokens` генерирует Kotlin/Swift (W9a); в P4-1a — Rust/CSS scaffold.
- `layout/` — machine SoT размещения (закон — [`client_trellis.md`](../documents/design/client_trellis.md)); layout-файлы `design/layout/<platform>/<surface>.json` создаются rollout G-2/G-3, сейчас есть только inventory/registry/ledger.
- Гейты размещения: `node tools/trellis/cli.mjs --job coverage` / `--job validate` / `--job conformance --measurements <file>`; `cargo test -p flora-trellis`.
