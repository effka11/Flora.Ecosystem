# ADR-03 — Engine/seam policy: FGCE only engine, FGT/FGUI libraries, ui-driver host

- Статус: `proposed`
- Дата: 2026-11-10
- Владелец: архитектор экосистемы
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §1, §3–§6, §10; [`products/fgce/docs/fgce.md`](../../products/fgce/docs/fgce.md)

## Контекст

FGCE — портативный 2D-движок композиции/растра: `deps = ∅`, `unsafe = forbid`, C ABI v3, conformance §12. Текст (FGT) и сессия ввода (FGUI) сложны, но не имеют второго независимого релизного цикла. Если сделать их движками, появляются второй/третий ABI и conformance-продукты до потребителя. Если растворить FGCE в новом движке, ломается контракт поставки (копируемый каталог + точная версия) и переносимость ядра.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Один god-движок | Одна дверь на всё | Нарушает `deps = ∅`; semver растра тянется за текстом; conformance необозрим |
| B. Растворить FGCE в новом движке | Новый API | Ломает поставку, `unsafe = forbid`, §12, переносимость |
| C. Много мелких движков | Изоляция | Дублирование примитивов, N² швов, лишние копии кадра |
| D. FGCE — engine; FGT/FGUI — stateful-библиотеки; `ui-driver` — host | Один engine и один byte-контракт; текст/ввод — типизированные библиотеки; ABI по триггеру | Нужен `ui-driver` и `ViewLayer`-контракт |

## Решение

Принимается **вариант D**.

- FGCE остаётся единственным engine: дерево боксов, эталон, живая решётка, растр/вектор в целых sPx, один писатель байтов `span`, C ABI v3.
- FGT и FGUI — stateful-библиотеки в `libs/fgt`/`libs/fgui`; типизированный Rust-API, без `TEXT_ABI`/`UI_DECISION_ABI` до промоушена.
- `ui-driver` — host-крейт `apps/_shared/ui-driver`: порядок кадра, DTO, island lifecycle, маппинг `UiDecision` → `fgce::Request`. Состав уточняется [`ADR-12`](adr_12_track_b_seam.md) (`proposed`): orchestrator + `fgce-adapter` + `text-adapter`.
- `ViewLayer`/`ViewNode` — read-only view-tree contract в `flora-ui-contracts::view`; типы FGCE в контракт не входят; `ui-driver` маппит `ViewNode` в `fgce::Entity`/`Group`/`Arbitrary`. Минимальная форма и seam budget — [`next_architecture.md`](../../next_architecture.md) §3, §5.
- `InteractionMap` пишет только view-layer; `hit_slop` — hit-политика view-layer (role/токены + override), не семантика FGUI.
- Промоушен FGT/FGUI в продукт с ABI — только по триггеру: (1) отдельная wasm/FFI-поставка внешнему потребителю; (2) второй независимый релизный цикл; (3) требование байт-детерминированного conformance-контракта.

## Последствия

- Один engine и один byte-контракт; FGT/FGUI не платят за ABI/conformance до потребителя.
- `libs/ui-contracts` host-neutral; `fgui`/`fgt` не зависят от app-крейтов.
- `ViewLayer` имеет seam budget: не более 12 полей и 6 методов до пересмотра.
- FGT/Desktop/canvas-ui остаются conditional до named продукта.
- Любое расширение FGCE (текст, ввод, анимация, градиенты) — отдельное решение с версией контракта.

## Пересмотр

Триггеры: отдельная wasm/FFI-поставка FGT/FGUI; второй релизный цикл; требование conformance; старт W3/W5a-min/W6b. Пересмотр — до W3/W5a-min.
