# ADR-12 — Track B seam refinement: island session, adapter split, contracts feature-gating

- Статус: `proposed`; частично superseded by [`ADR-13`](adr_13_stage2_resequencing.md) (`proposed`) и [`ADR-14`](adr_14_web_single_substrate.md) (`accepted` 2026-11-22)
- Дата: 2026-11-10
- Владелец: архитектор экосистемы совместно с владельцами Web и безопасности
- Supersedes (частично): [`ADR-03`](adr_03_engine_seam.md) (состав `ui-driver`), [`ADR-08`](adr_08_stage2_scope.md) (скоуп W5a; оценки)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §1, §3–§6, §7.2, §7.4, §10, §11, §12

## Контекст

Независимое ревью ревизии 10 выявило три места, где committed-скоуп тяжелее потребителя:

1. **W5a FGUI закоммичен ради 2–3 нетекстовых web-островов.** FGUI владеет focus, scroll, drag, selection и caret; для островов «превью композера, коллажи, визуализация музыки» достаточно focus/activation/pointer/hover и `InteractionMap`. Полная сессия нужна Desktop или committed canvas-продукту, которых пока нет.
2. **`ui-driver` — god-adapter.** Один host-крейт владеет порядком кадра, `FrameStamp`, маппингом `ViewNode` → FGCE, `Snapshot` → `NodeView`, `UiDecision` → `fgce::Request`, загрузками, текстовыми плейсментами и island lifecycle. Его трудно тестировать изолированно; второй host или engine меняет его целиком.
3. **`flora-ui-contracts` смешивает view- и session-контракты.** `ViewLayer` нужен Track B; `SessionSnapshot`/`InteractionMap`/`FrameStamp` — только Track B. Один крейт без feature-gating заставляет Track A компилировать лишние DTO.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить W5a FGUI и `ui-driver` как есть | Один план, минимум правок | Полная сессия и god-adapter в committed-скоупе без потребителя; исключение Track A → Track B остаётся |
| B. W5a-min `IslandSession` для W7b2b; W5a-full FGUI — conditional; `ui-driver` разделён на orchestrator + `fgce-adapter` + `text-adapter`; contracts feature-gated; DOM-зеркало в `apps/_shared/dom-mirror` | Скоуп соответствует потребителю; швы тестируемы; Track A не зависит от session-DTO | Больше крейтов; нужен W0b workspace/gates; island-сценарии сложнее полного FGUI |
| C. Убрать острова из committed-скоупа | Минимальная сложность | Противоречит accepted ADR-08; теряется web-потребитель FGCE |

## Решение

Принимается **вариант B**.

**Island session.** W5a делится на две части:

- `W5a-min` — `IslandSession` в `apps/_shared/island-session`: hit-test, hover, pressed, focus, activation, pointer capture; `SessionSnapshot` содержит только `focused_id`/`pressed_id`/`hover_id`; selection, caret, IME и scroll offsets не входят. `apps/_shared/canvas-ui` остаётся view-layer; DOM-зеркало обязательно; `InteractionMap` пишет view-layer.
- `W5a-full` — полный FGUI (focus traversal, scroll, drag, selection, caret) — conditional по триггеру ADR-03 (Desktop или committed canvas-продукт). W7b2b использует `W5a-min`, не FGUI.

**Adapter split.** `apps/_shared/ui-driver` остаётся оркестратором: порядок кадра, `FrameStamp`, чтение `ViewLayer`, расписание `Upload`, island lifecycle. Маппинг выносится:

- `apps/_shared/fgce-adapter` — `ViewNode` → `fgce::Entity`/`Group`/`Arbitrary`, `fgce::Snapshot` → `NodeView`/`SnapshotSource`, `UiDecision` → `fgce::Request`;
- `apps/_shared/text-adapter` — `TextFrame` → placements/caret geometry; только в сборке с FGT (W4);
- `ui-driver` и view-layer зависят от `flora-ui-contracts`, но не друг от друга; `canvas-ui → ui-driver` запрещён.

**Contracts feature-gating.** `flora-ui-contracts` сохраняет один крейт, но модули становятся features: `canvas` (`ViewLayer`/`ViewNode`, `InteractionSource`, `FrameStamp`, `SessionSnapshot`/`SessionSource`, `SnapshotSource`, `InteractionMap`, `UiDecision`) и `text` (`TextLayout`/`TextFrame`/`TextGeometryRef`, только W4). Track A не компилирует contracts; FGUI/`IslandSession` — `canvas`; `canvas-ui` и `ui-driver` — `canvas`; `text` — W4. `dom-mirror` удалён из target (ADR-14); web islands/Track B — Desktop-only (ADR-14/16).

**Оценки.** W5a — 6–10 инж.-нед. = W5a-min 3–5 + W5a-full 3–5. Committed до go/no-go (1a + 1b-shell + W3 + W5a-min + W5b1 + W6b) — **41–64**; всего до конца пилота — **57–90**. Пилот incremental 16–26, с 1b-shell 25–41; путь 1a + 1b-shell + Stage 2 — 146–231; полный с 1b-state/domain — 156–247. Числа — только [`documents/plan/estimates.md`](../plan/estimates.md).

## Последствия

- ADR-08 в части «W5a = FGUI» считается изменённым: committed — W5a-min; W5a-full — conditional. ADR-03 в части состава `ui-driver` уточняется этим ADR.
- W0b добавляет в workspace/валидатор `apps/_shared/fgce-adapter`, `apps/_shared/text-adapter`, `apps/_shared/island-session`, `apps/_shared/dom-mirror`; `apps/_shared/canvas-ui` остаётся view-layer.
- W7b2b DoD: `IslandSession` + DOM-зеркало + `InteractionMap`; полный FGUI не требуется. W5a-full остаётся в условной ветке.
- Track A (app view) не импортирует `flora-ui-contracts`; `dom-mirror` в target отсутствует. `flora-web` не вводится (ADR-15).
- `W5a-min` не поддерживает selection/caret/IME; остров с редактируемым текстом или сложным скроллом в W7b2b не входит. Это записанное ограничение, а не «потом».
- Бюджеты: page total и компонентные cap'ы (client/islands/DOM) — только [`documents/perf/budgets.md`](../perf/budgets.md); `InteractionMap` и island session входят в island budget.
- Ссылки accepted ADR-05/08 на `W7b2`/`W5a` читаются как `W7b2a` (FSM/route groups) и `W5a-min`; accepted ADR не редактируются, эта ADR фиксирует errata.

## Пересмотр

Триггеры: W7b2b go/no-go; появление committed canvas-продукта/Desktop (W5a-full); island-сценарий с selection/IME/scroll; второй host, требующий другого engine. Пересмотр — до W7b2b и после W7b1.

## Примечание ревизии 11

[`ADR-13`](adr_13_stage2_resequencing.md) (`proposed`) переносит W5a-min за W7b1 go/no-go, переводит web-острова в DOM-first и сводит `IslandSession`/FGUI в один `libs/fgui` с features `min`/`full`. Этот ADR сохраняется как решение о разделении seam (orchestrator + adapters + contracts features); размещение сессии и committed-скоуп web-острова после принятия ADR-13 читаются по ADR-13.

## Примечание ревизии 13

Body приведён к [`ADR-14`](adr_14_web_single_substrate.md) (`accepted` 2026-11-22)/[`ADR-15`](adr_15_target_v13_closure.md) (`proposed`): features `canvas`/`text`, `ViewLayer` + `InteractionSource`, `dom-mirror` и web islands удалены, Track B — Desktop-only. Разделение `ui-driver`/`fgce-adapter`/`text-adapter` и правило «один писатель `InteractionMap`» сохраняются; frame transaction — ADR-15.

## Примечание ревизии 15

Track B seam не меняется; `render-contracts` переезжает в `libs/render_contracts`; `wasm-entry` — единственный `cdylib` Track A, Track B его не содержит.
