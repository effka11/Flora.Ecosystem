# Client trellis — закон размещения клиентского UI

**Статус:** нормативный (ADR-28, 2026-12-12; уточнён ADR-29). Действует для `apps/web`, `apps/gov` и `apps/mobile`. Дополняет [`flora_grid.md`](flora_grid.md): квант, шаблоны и `s = k/5` остаются там; здесь — **закон рёбер и модель размещения**. FGCE-закон пикселя — [`fgce.md`](../fgce/fgce.md); client trellis строже по краям и не использует FGCE-движок в UI-пути.

## 1. Термины

| Термин | Значение |
| --- | --- |
| Fine-клетка | 5 px при `s = 1`; шаг `k = 5s` sPx, `primary = 3k` |
| Span | Размер бокса в целых fine-клетках: `far − near + 1` |
| Ребро | Левая/правая/верхняя/нижняя граница бокса; координата в sPx от origin кадра |
| Nudge | Явный сдвиг **конкретного ребра** в sPx; по умолчанию `0` для каждого ребра |
| Surface | Экран/маршрут, для которого существует дерево боксов |
| Platform | `web`, `gov`, `mobile`; layout-путь — `design/layout/<platform>/<surface>.json` |
| Frame | Доступная область в fine-клетках: web — 384×189 (128×63 primary), mobile — из живого окна |
| Surface inventory | `design/layout/surfaces.json`: committed route → layout-файл или `N/A` с причиной |
| Committed route set | `design/layout/committed_routes.json` — checked-in зеркало **file inventory** `committed_routes.md` (22 web / 10 Gov / 47 mobile); ключ — `platform + path`, не route: у `_layout`/`+html` route отсутствует, у legacy redirects повторяется; `route` — необязательное поле; count-тест против `committed_routes.md`; surface coverage ведёт `surfaces.json` |

Файлы-оболочки (`_layout`), redirects, entry и `+html` отдельными surface не являются: они маппятся на родительский surface или помечаются `N/A` в surface inventory.

## 2. Закон рёбер

1. Положение и размер бокса выражаются **только целыми fine-клетками**. Край по умолчанию лежит ровно на линии fine-клетки.
2. **Арифметика.** Клетки нумеруются `0…N−1`; бокс занимает `near…far` включительно. В sPx относительно origin кадра:
   - `near_edge = near × k + nudge_near`;
   - `far_edge = (far + 1) × k + nudge_far`;
   - `extent = far_edge − near_edge`; `span = far − near + 1`.
   Если заданы `size`, то `far = near + size − 1`; если заданы оба края (`left`/`right` от родителя), то `near`/`far` вычисляются из родителя. Дальняя сторона всегда получает `+1` клетку — иначе бокс на одну клетку короче.
3. **Nudge — per-edge и только явный.** `nudge: { left, top, right, bottom }`, каждое поле по умолчанию `0`. Nudge объявляется в layout-файле с `reason` и `owner`, попадает в ledger `design/layout/nudges.json`; ledger — авторитет, копия в layout-файле должна совпадать с ним, расхождение — ошибка. Недекларированный nudge — ошибка валидатора.
4. **Предел nudge.** `|nudge_edge| ≤ k_min(surface) − 1`, где `k_min` — минимальный шаг среди шаблонов `s`, на которых surface рендерится (web: `k_min` из `design/grid.json`; mobile: `k_min` из mobile-шаблона). Nudge, валидный на большом `s` и невалидный на малом, запрещён.
5. Запрещены: полуклетки, дробный origin клетки, проценты, `round(N × s)` как координата, `transform: scale` раскладки, шаг, умноженный на DPR.
6. Стороны бокса включительны: `span = far − near + 1` (как в FGCE §3.2). Пиксельная ширина — `far_edge − near_edge`.
7. **Hairline** — ровно 1 px: web — 1 CSS px, native — 1 device px; рисуется **внутри** ребра, ребро не двигает; web-бокс использует `box-sizing: border-box`. Фокус-ринг — внутри ребра или оверлеем, без сдвига раскладки.
8. Текст, иконки и кегль внутри `BoxKind::Content` могут быть контентного размера; фрейм контентного бокса обязан быть сеточным. Оптические сдвиги — только внутри контента.
9. **Scroll — layout-space.** Ряды списка имеют фиксированную высоту в клетках; scroll offset не является nudge и не меняет ожидаемые рёбра. Conformance измеряется в покое (`scrollTop = 0`) и на snap-позициях; sticky-элементы — `decor`/`overlay` с объявленным kind.

## 3. Дерево боксов

```json
{
  "surface": "feed",
  "platform": "web",
  "frame": { "cols": 384, "rows": 189 },
  "boxes": [
    { "id": "header", "parent": null, "kind": "container",
      "anchor": { "left": 0, "top": 0, "right": 0 },
      "size": { "h": 12 }, "gap": 1 },
    { "id": "list", "parent": null, "kind": "container",
      "anchor": { "left": 1, "top": 13, "right": 1, "bottom": 1 }, "gap": 1,
      "repeat": { "axis": "y", "item": "post", "item_h": 30, "gap": 1, "fill": true } },
    { "id": "post", "parent": "list", "kind": "container",
      "anchor": { "left": 0, "right": 0 }, "size": { "h": 30 },
      "nudge": { "left": 0, "top": 0, "right": 1, "bottom": 0,
                 "reason": "optical play-button inset", "owner": "design" } },
    { "id": "post_text", "parent": "post", "kind": "content",
      "anchor": { "left": 1, "top": 3, "right": 1, "bottom": 1 } }
  ]
}
```

- `parent = null` — бокс привязан к frame; иначе — к родителю.
- `anchor` — зазоры в fine-клетках от рёбер родителя; `left + right` задаёт растяжение; `size.w/h` — фиксированный span. Одно из двух: либо оба края (`left`+`right`), либо `size`.
- `gap` — зазор между детьми контейнера, в fine-клетках.
- `kind`: `container` (раскладывает детей), `content` (фрейм сеточный, содержимое свободное), `decor`/`overlay` (слой; перекрытие разрешено только с объявленным kind).
- `repeat` — список: `axis`, `item` (id шаблонного ребёнка), `item_h` (fine-клетки), `gap`, `fill`. Число рядов — `max(0, floor((available + gap) / (item_h + gap)))`; каждый ряд получает те же width-anchors и высоту `item_h`. Шаблон `item` в `boxes` не рендерится отдельно — резолвер размножает его N раз. Переменная высота ряда в trellis-surface запрещена; виртуализация использует ту же высоту.
- `nudge` — per-edge, см. §2.3; необязателен.
- Порядок детей — порядок в массиве; z — порядок при перекрытии.

## 4. Резолв

- Вход: surface, platform, frame (fine cols/rows), `s`; выход: прямоугольники в sPx и список нарушений.
- Арифметика целочисленная: `edge = cell × k + nudge`; никакого деления с плавающей точкой.
- **Система координат conformance — frame-relative.** Origin кадра измеряется и вычитается; origin может быть дробным CSS px при центрировании и **не является ребром**. Ожидаемые рёбра — целые числа относительно origin; допуск для computed geometry — 0 (измерение в CSS px, browser zoom 100%).
- Web: frame фиксирован шаблоном (384×189 fine при `s = 1`); камера выбирает `s` по [`flora_grid.md`](flora_grid.md).
- Mobile: frame выводится из живого окна (`count = ceil(span / k)`, лист ≥ окна, как FGCE §3.4); `s` — из mobile-шаблона; conformance — в dp/pt, Android: SM-S931B 360×780, 320-wide, tablet 800-wide; iOS: iPhone 15 393×852, SE 320-wide; font scale 100%/200%.
- Валидатор: рёбра на линиях (или объявленный nudge), `|nudge| ≤ k_min − 1`, отсутствие пересечений вне `decor/overlay`, вложенность в родителя, отсутствие выхода за frame, корректный `repeat`.
- **Coverage.** `design/layout/committed_routes.json` — machine-readable **file inventory** (22/10/47; checked-in зеркало `committed_routes.md`, count-тест): уникальный ключ — `platform + path`; `route` необязателен (у `_layout`/`+html` отсутствует, у legacy redirects повторяется). `design/layout/surfaces.json` — source of surface coverage: каждая запись inventory смаплена на surface с layout-файлом либо на родительский surface/`N/A` с причиной (shell/redirect/entry/`+html`). `trellis:coverage` падает, если запись inventory не смаплена, `N/A` без причины, surface без layout-файла или в `surfaces.json` есть surface без записи inventory. Файлы создаются в `G-1`; до G-1 coverage-гейт не активен.

## 5. Модули и потребители

| Слой | Где | Роль |
| --- | --- | --- |
| Числовой SoT | `design/grid.json` | квант, шаблоны, `sPx`-лестница |
| Размещение SoT | `design/layout/<platform>/<surface>.json` + `nudges.json` | деревья боксов и ledger |
| Coverage SoT | `design/layout/surfaces.json` + `design/layout/committed_routes.json` | file inventory (ключ `platform + path`) → surface; surface → layout/`N/A` |
| Валидатор/резолвер | `libs/flora_trellis` | чистый Rust: типы, `validate`, `resolve`, conformance; без deps/`unsafe`; wasm32 + native |
| Генератор | `libs/flora_tokens` | читает оба SoT, валидирует через `flora_trellis`, генерирует CSS-классы (web/gov) и cell-константы (Kotlin/Swift) |
| Web/Gov | `apps/social_web`, `apps/gov_web` | grid-item по классу; шаг — `var(--flora-grid-step-fine)`; без inline styles и JS-измерений |
| Mobile | `apps/mobile` (native) | нативная раскладка из cell-констант × живой шаг; без bridge-вызовов на кадр |
| Conformance | `libs/flora_trellis/tests`, `tools/trellis/*` | web — Playwright computed geometry; mobile — Compose UI test bounds / XCUITest `frame` (GeometryReader для custom); expected — frame-relative |

`flora_trellis` не входит в runtime UI: генерация и проверки — build/CI; платформы считают `клетка × шаг` сами. Нормативное ребро `libs/flora_tokens → libs/flora_trellis` разрешено (architecture §2.3); `flora_trellis` не зависит от `flora_tokens`.

## 6. Производительность

- Ноль дополнительной runtime-работы: web — статический CSS; mobile — нативная раскладка; ресайз/смена `s` меняет только шаг.
- Резолв — только в CI/генерации; на кадр, скролл и ввод не вызывается.
- Запрещены: JS-измерения раскладки, `getBoundingClientRect` в цикле раскладки, per-frame bridge, inline styles на web (CSP `style-src-attr 'none'`).

## 7. Отличие от FGCE

FGCE разрешает внутриклеточный `spx` как обычную координату. Client trellis делает `nudge = 0` дефолтом для каждого ребра и требует явного объявления любого сдвига. FGCE-движок (растр/вектор) в клиентский UI не входит; заимствуются только целочисленная арифметика, включительные стороны и формула живой решётки.

## 8. Гейты

- `trellis:validate` — 0 нарушений для всех layout-файлов; ledger nudges без недекларированных записей; per-edge nudge ≤ `k_min − 1`.
- `trellis:coverage` — каждая запись `design/layout/committed_routes.json` смаплена на surface с layout-файлом или на родительский surface/`N/A` с причиной; count-тест 22/10/47 против `committed_routes.md`; нет лишних записей.
- `trellis:drift` — generated CSS/Kotlin/Swift соответствуют SoT.
- `trellis:conformance` — прямоугольники совпадают на эталонных `s`/viewport/device; 0 edge mismatches в frame-relative координатах; файлы-оболочки/redirects проверяются через родительский surface или `N/A`.
- `visual_parity` — отдельный screenshot-gate: скриншоты и состояния по [`visual_parity.md`](../plan/visual_parity.md); не заменяет `trellis:conformance` и не измеряет рёбра.
- Скан изменённых UI-файлов: raw-placement px только в allowlist (hairline/content/nudge-ledger).
- Бюджеты `budgets.md` не меняются; деградация раскладки — gate, не residual.
