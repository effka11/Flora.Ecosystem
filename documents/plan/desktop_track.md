# Desktop Track B — future reference (not developed)

**Статус:** **Desktop не разрабатывается в target rev 21** ([`ADR-22`](../adr/adr_22_platform_ui_substrates.md); [`ADR-17`](../adr/adr_17_desktop_product_start.md) — deferred/reserved). Reserved shells — `apps/social_desktop` и `apps/gov_desktop` (README-only). Desktop-крейты и волны `W3/W4/W5a/W5b/W6` не создаются. Этот документ — future reference для запуска Desktop отдельным ADR после `W7c`/`W9e`; его правила не блокируют web/mobile и не являются DoD.

**Назначение:** future-reference детального дизайна Track B (FGCE-поверхность, текст, сессия ввода, кадр, a11y). [`next_architecture.md`](../../next_architecture.md) §4 держит только reserved-карточку и условия запуска.

## 0. Product card

| Поле | Значение |
| --- | --- |
| Продукт | Desktop — нативный desktop-клиент Flora |
| Класс | `app` (announced, in development) |
| Назначение | FGCE-поверхность + Rust-домен + нативный a11y/IME |
| Scope | окно, ввод, текст, FGCE, `canvas-ui`, a11y, frame transaction |
| Non-goals | замена web-UI; Mobile canvas; второй движок; web-target Track B |
| Success metrics | input-to-photon p95, frame CPU p95, RSS, a11y parity, dev velocity, defect rate |
| Гейты | W6 validation, ADR-03/12, product cutover ADR |
| Риски | a11y/IME нативно; GPU/CPU бюджет; дублирование view-layer с web |

## 1. Scope

| Входит | Не входит |
| --- | --- |
| `apps/social_desktop` / `apps/gov_desktop` — host, окно, ввод, платформа (reserved) | `apps/social_web`, `apps/gov_web`, `apps/social-mobile` |
| `fgce` + `fgce-wasm` — единственный engine | второй движок/растр |
| `libs/ui-contracts` (`canvas`, `text`) | Track A-зависимость от contracts |
| `libs/fgui` features `min`/`full` | FGCE/fgui на Mobile |
| `apps/_shared/ui-driver` | `ui-driver` в web-target |
| `apps/_shared/fgce-adapter` | `fgce-adapter` в web-target |
| `apps/_shared/text-adapter` (W4) | FGT в web-target |
| `apps/_shared/canvas-ui` — view-layer | `canvas-ui` в web-target |
| `a11y` (AccessKit/нативный адаптер) | DOM-зеркало web-острова |

`apps/social_desktop`/`apps/gov_desktop` содержат только README; Desktop не разрабатывается (ADR-22). Этот документ — future reference; волны W3/W4/W5a/W5b/W6 и product cutover не планируются. Запуск — future ADR after `W7c`/`W9e`.

## 2. Инварианты

1. **Один engine.** `fgce` — единственный движок композиции/растра; `deps = ∅`, `unsafe = forbid`, C ABI v3. Расширения — через хост.
2. **Один island runtime на процесс/окно.** Второй runtime запрещён; лимиты — `documents/perf/budgets.md`.
3. **Один писатель `InteractionMap`.** Карту пишет только view-layer; `ui-driver`/`fgce-adapter` не дописывают флаги.
4. **Frame transaction.** `InteractionMap` и `Snapshot` публикуются одной транзакцией; mismatch поколений — ошибка кадра, не runtime-state. Stale-map fallback запрещён. Retry bound — §5.
5. **Стабильный `NodeId`.** `NodeId` — из `libs/view_id`; list items — из доменного ID (message/profile), reorder не меняет id; `NodeId(0)` — окно.
6. **Семантика — first class.** Интерактивный узел без `InteractionMap` не готов; геометрия без семантики не является a11y-деревом.
7. **Только read-only порты.** `ViewLayer`, `InteractionSource`, `SnapshotSource`, `SessionSource`, `TextGeometryRef` — visitor/trait без владения и без возврата внутренних типов.
8. **`fgui` не выводит семантику из геометрии.** Hit-test — членство в `InteractionMap` + role/focusable/scrollable; порядок — обратный `Snapshot` (front-to-back), `hit_slop` применяется.

## 3. Крейты

| Крейт | Роль | Зависимости |
| --- | --- | --- |
| `fgce` / `fgce-wasm` | engine + C ABI wrapper | `deps = ∅`; `unsafe = forbid` в ядре |
| `libs/view_id` | стабильный `NodeId` для hydration и Track B | только внешние |
| `libs/ui-contracts` | `canvas`: `ViewLayer`/`ViewNode`, `InteractionSource`, `FrameStamp`, `SessionSnapshot`/`SessionSource`, `SnapshotSource`, `InteractionMap`, `UiDecision`; `text`: `TextLayout`/`TextFrame`/`TextGeometryRef` | `libs/view_id`, только внешние |
| `libs/fgui` | session: feature `min` — `IslandSession`; feature `full` — focus traversal, scroll, drag, selection, caret | `libs/ui-contracts` (`canvas`), external pure-Rust |
| `libs/fgm` | motion: `Show`/opacity по кривой | external pure-Rust |
| `libs/fgfx` | effects: пре-блюренная маска для `Blit` | external pure-Rust |
| `libs/a11y` | semantic tree из `SnapshotSource` + `InteractionMap` + `SessionSnapshot`; платформенный адаптер — в хосте | `libs/ui-contracts` (`canvas`), external pure-Rust |
| `libs/fgt` (W4) | текстовая stateful-библиотека: fontdb, shaping, atlas | `libs/ui-contracts` (`text`), `parley`/`cosmic-text`, `swash`, `fontdb` |
| `apps/_shared/fgce-adapter` | `ViewNode` → `fgce::Entity`/`Group`/`Arbitrary`; `Snapshot` → `NodeView`/`SnapshotSource`; `UiDecision` → `fgce::Request` | `libs/ui-contracts`, `fgce` |
| `apps/_shared/text-adapter` | `TextFrame` → placements/caret geometry | `libs/ui-contracts` (`text`), `fgt` |
| `apps/_shared/ui-driver` | frame order, `FrameStamp`, `Upload`, island lifecycle | `libs/ui-contracts`, adapters, `fgui` |
| `apps/_shared/canvas-ui` | view-layer: widget set, layout, `InteractionMap` | `libs/ui-contracts` (`canvas`) |

`ui-driver` зависит от view-layer и адаптеров; обратное ребро `canvas-ui → ui-driver` запрещено. `fgui`/`fgt` не импортируют `fgce`/`canvas-ui`.

## 4. Кадр

```mermaid
sequenceDiagram
    participant P as Платформа
    participant V as View-layer
    participant H as ui-driver
    participant X as fgce-adapter
    participant S as fgui min/full
    participant T as text-adapter (W4)
    participant G as FGCE
    participant A as a11y

    V->>H: view tree + InteractionMap (view_generation)
    P->>H: pointer / key / wheel / IME
    H->>T: text runs (text, style, width, locale)
    T-->>H: TextFrame (placements + atlas patch + line boxes / caret)
    H->>X: ViewNode
    X->>G: Begin
    X->>G: Upload (новые/изменённые атлас, картинки, тени)
    X->>G: Entity / Group / Show / Place
    G-->>X: Snapshot (generation, nodes)
    X-->>H: NodeView / SnapshotSource
    H->>S: FrameStamp + events + SnapshotSource + InteractionMap (+ TextGeometryRef при FGT)
    S-->>H: UiDecision + SessionSnapshot
    H->>X: UiDecision
    X->>G: Request (Show / Place / Clip)
    H->>X: End
    X->>G: End
    G-->>X: Pixels
    X-->>H: Pixels
    H->>P: показать буфер (device pixels)
    H-->>A: FrameStamp + SnapshotSource + InteractionMap + SessionSnapshot (+ TextGeometryRef при FGT)
    A-->>P: дерево доступности
```

Порядок фиксирован `ui-driver` и проверяется одним golden-фикстуром. `Snapshot` запрашивается после применения view-tree/motion и до сессии; при неизменном дереве/motion переиспользуется последний `Snapshot`, его поколение идёт в `FrameStamp.snapshot_generation`. `ViewLayer` читается один раз за кадр; второй `Vec<Node>` не материализуется.

## 5. Frame transaction и retry

- `ui-driver` собирает `InteractionMap` + `Snapshot` + `FrameStamp` одной транзакцией.
- `fgui` принимает карту только при `map.view_generation == frame.view_generation`; снимок — при `SnapshotSource::generation() == frame.snapshot_generation`.
- Semantic-only изменение (label/locale/disabled/state/relations) увеличивает `view_generation`, даже если `Snapshot` переиспользуется.
- Mismatch: dev/CI — fail; prod — кадр не публикуется, security/telemetry event, retry. **Retry bound** — не более двух повторных сборок на кадр; при исчерпании — кадр пропускается, планируется следующий, счётчик уходит в telemetry. Stale-map fallback запрещён.
- `InteractionMap` обновляется инкрементально: полный rebuild — только при смене route/tree root; semantic-only — dirty subtree. Удалённые узлы убираются в той же dirty-subtree транзакции; `NodeId` не переиспользуется в пределах route generation; stale id отклоняется.

## 6. Контракты

| DTO | Владелец | Писатель | Читатели |
| --- | --- | --- | --- |
| `ViewLayer`/`ViewNode`/`ViewNodeRef` | `libs/ui-contracts` (`canvas`) | view-layer | `ui-driver`, `fgce-adapter` |
| `InteractionMap`/`InteractionSource` | `libs/ui-contracts` (`canvas`) | view-layer | `fgui` min/full, a11y |
| `SnapshotSource`/`NodeView`/`NodeViewRef` | `libs/ui-contracts` (`canvas`) | `fgce-adapter` | `fgui`, a11y, `ui-driver` |
| `SessionSnapshot`/`SessionSource` | `libs/ui-contracts` (`canvas`) | `fgui` min/full | a11y, host |
| `FrameStamp` | `libs/ui-contracts` (`canvas`) | `ui-driver` | `fgui`, a11y |
| `UiDecision` | `libs/ui-contracts` (`canvas`) | `fgui` min/full | `fgce-adapter` |
| `TextFrame`/`TextLayout`/`TextGeometryRef` | `libs/ui-contracts` (`text`, W4) | `fgt` | `text-adapter`, `canvas-ui`, `fgui` full, a11y |

`InteractionMap` — обязательный sidecar интерактивного узла: `id`, `view_generation`, `role`, `label`/`description`, `state`, `focusable`, `disabled`, `scrollable`, `hit_slop`, `relations`, `order`. Seam budget — ≤ 12 полей / 6 методов. Схема additive-only, `#[non_exhaustive]`, unknown fields tolerated.

`ViewLayer::view_generation` — единственный источник поколения представления; `InteractionMap.view_generation` обязан совпадать. `SnapshotSource::generation` — отдельно. `SessionSnapshot` не входит в `InteractionMap`.

## 7. `fgui` min/full

- **`min` (`IslandSession`)**: `focused_id`, `pressed_id`, `hover_id`, pointer capture, activation. Без selection/caret/IME/scroll. `SessionSnapshot` — только focus/pressed/hover.
- **`full`**: focus traversal, scroll, drag, selection, caret. Text-editing widget (buffer, undo/redo, IME-preedit) остаётся в `canvas-ui`, не в `fgui`.
- `fgui` не импортирует `fgce` и не копирует дерево; `TextGeometryRef` — только `full` + FGT (W4).

## 8. FGT (W4)

- `libs/fgt` — stateful-библиотека: fontdb, fallback, shaping (`parley`/`cosmic-text`), кэш раскладки, атлас глифов (Alpha8/Rgba8), line boxes/caret geometry.
- Не рисует и не импортирует FGCE; `ui-driver` совмещает placements с FGCE.
- `TEXT_ABI` — только при отдельной wasm/FFI-поставке; до этого typed Rust API.
- Шрифты/ICU — bundled subset, лицензия, бюджет; W4 gate.

## 9. a11y

- `a11y` получает `SnapshotSource` + `InteractionMap` + `SessionSnapshot` (+ `TextGeometryRef` при FGT) и строит semantic tree.
- Платформенный адаптер — AccessKit/нативный; DOM-зеркало web-острова не вводится.
- Минимум: keyboard traversal, focus trap, disabled/selected, scroll-контейнеры, labels/relations, AccessKit snapshot.
- Без `InteractionMap` интерактивный узел Track B не считается готовым.

## 10. Волны и гейты

| Волна | Scope | Gate |
| --- | --- | --- |
| W3 | FGCE Desktop surface, C ABI, island lifecycle, `fgce-adapter`, `libs/ui-contracts` (`canvas`) | байтовый паритет, p95/RSS, один engine на canvas |
| W5a-min | `fgui` `min`, `canvas-ui` view-layer, `ViewLayer`/`NodeId`/`HitPolicy`, frame transaction | fixtures, focus retention, no selection/caret/IME/scroll |
| W5b1 | motion/fx | golden motion/effect fixtures |
| W4 | FGT, `text-adapter`, `TextGeometryRef`, atlas | shaping/bidi/emoji/caret fixtures, budgets |
| W5a-full | `fgui` `full`, полный widget set | keyboard/scroll/selection parity |
| W5b2 | a11y canvas | AccessKit/ARIA snapshot, keyboard/a11y parity |
| W6 | Desktop spike | feed/profile; messages — только при committed W2d; AccessKit snapshot, real IME/screen reader (human) |

Все волны — future Desktop reference; они не входят в план, не блокируют web Stage 2A/2B и Mobile. W4/W5b2/W6 — только через future ADR.

## 11. Бюджеты

Только [`documents/perf/budgets.md`](../perf/budgets.md): frame CPU p95, input-to-photon, RSS, atlas upload, FGT shaping/cache/atlas, `InteractionMap` entries/bytes/rebuild, Desktop islands count/memory/runtime modules. Числа здесь не дублируются.

## 12. Границы

- Track B не импортирует Track A-реализацию и не входит в web-target.
- `libs/*` host-neutral: `libs/* → apps/*` и `libs/* → products/*` запрещены.
- `apps/* → apps/_shared/*` разрешено; обратное — нет.
- `fgce` не получает текст, ввод, анимацию, градиенты; расширения — через хост.
- Web canvas-остров — только новый ADR с named сценарием, `InteractionMap` и a11y-набором.
