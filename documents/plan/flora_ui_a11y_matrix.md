# A11y component matrix — flora-ui (W6b)

Матрица фиксирует фактический ARIA-контракт 33 публичных builder'ов `flora-ui`, то есть только те атрибуты, которые эмитит `apps/_shared/ui/src/components.rs`. Правила поведения (фокус-ловушка, roving `tabindex`, открытие меню, таймеры тостов) принадлежат behaviour layer и здесь намеренно не описаны.

## Как проверяется

- Тест `component_a11y_matrix` в `apps/_shared/ui/tests/component_artifacts.rs` обходит `Element`-дерево, собранное каноническим sample каждого компонента, и ищет элементы по тегу, атрибуту или классу. Разбор HTML-документа не используется.
- Каждая строка таблицы соответствует одному элементу таблицы `MATRIX` в тесте; имя evidence — `component_a11y_matrix[<component>]`, где `<component>` совпадает с именем builder'а.
- Набор компонентов заморожен: тест падает, если список в тесте расходится с 33 builder'ами из `apps/_shared/ui/src/lib.rs` (`tone_token` и `valid_field_identifier` — не компоненты).
- Golden HTML тех же samples — `apps/_shared/ui/tests/snapshots/component_html.txt`, тест `component_html_snapshot_matches_golden`.
- Для состояний, которые меняют role/aria-контракт, тест дополнительно проверяет alternate-состояния: `alert [info tone]`, `avatar [initials fallback]`, `badge [dot badge]`, `divider [horizontal orientation]`, `progress [indeterminate]`, `toast [error tone]`.
- Отсутствие `role` у нативных и layout-элементов зафиксировано явными проверками `AttrAbsent`, а не пропуском строки.

## Матрица

| Component | Root tag | Role/ARIA contract | Evidence |
| --- | --- | --- | --- |
| `alert` | `div` | `role="alert"` для `error`/`warning`, `role="status"` для `info`/`success`; title и message — обычные `p` без role | `component_a11y_matrix[alert]` |
| `avatar` | `span` | `role="img"` + `aria-label` = display_name; картинка — `img` с `alt=""`, fallback инициалов — `span aria-hidden="true"` | `component_a11y_matrix[avatar]` |
| `badge` | `span` | без `role`; текстовый бейдж читается как обычный текст; dot-вариант обязан нести `aria-label` | `component_a11y_matrix[badge]` |
| `breadcrumbs` | `nav` | `aria-label` на `nav`; `ol` без role; текущая страница — `span aria-current="page"`; ссылки — `a href` | `component_a11y_matrix[breadcrumbs]` |
| `button` | `button` | без явного `role` (нативная семантика); `type`; `disabled` + `aria-disabled="true"` в disabled-состоянии | `component_a11y_matrix[button]` |
| `card` | `section` | без `role` и `aria-label`; контейнер содержимого | `component_a11y_matrix[card]` |
| `checkbox` | `div` (wrapper `flora-ui-field`) | wrapper без `role`; `input type="checkbox"` + `label for`; hint/error связаны `aria-describedby`; ошибка — `aria-invalid="true"` и `p role="alert"` | `component_a11y_matrix[checkbox]` |
| `chip` | `span` | без `role`; видимая метка — текст элемента | `component_a11y_matrix[chip]` |
| `dialog` | `div` | `role="dialog"` + `aria-label`; `aria-modal="true"` при `modal`; title и body — `p` | `component_a11y_matrix[dialog]` |
| `divider` | `div` | `role="separator"` + `aria-orientation` = orientation (`horizontal`/`vertical`) | `component_a11y_matrix[divider]` |
| `empty_state` | `section` | без `role`; заголовок — `h2`, описание — `p` | `component_a11y_matrix[empty_state]` |
| `field` | `div` (wrapper `flora-ui-field`) | wrapper без `role`; `label for` → `input`; `aria-describedby` = `{id}-hint {id}-error`; ошибка — `aria-invalid="true"` и `p role="alert" id="{id}-error"` | `component_a11y_matrix[field]` |
| `form` | `form` | без `role` (нативный landmark); `action`, `method`, опциональный `aria-label` | `component_a11y_matrix[form]` |
| `hidden_input` | `input` | `type="hidden"` + `name` + `value`; без классов, без `role` | `component_a11y_matrix[hidden_input]` |
| `link` | `a` | без `role`; `href`; текущий пункт — `aria-current="page"` | `component_a11y_matrix[link]` |
| `list` | `ul` / `ol` | без `role`; опциональный `aria-label`; `aria-live` только для непустого после trim значения | `component_a11y_matrix[list]` |
| `list_item` | `li` | без `role` | `component_a11y_matrix[list_item]` |
| `menu` | `div` | `role="menu"` + `aria-label`; пункты — `button type="button" role="menuitem"`; `tabindex` не эмитится | `component_a11y_matrix[menu]` |
| `pagination` | `nav` | `aria-label`; ссылки — `a rel="prev"` / `a rel="next"` с `href`; статус страницы — `span` | `component_a11y_matrix[pagination]` |
| `progress` | `progress` | без `role` (нативная семантика); `aria-label`; determinate — `value` + `max="100"`, indeterminate — оба атрибута отсутствуют | `component_a11y_matrix[progress]` |
| `radio_group` | `div` | `role="radiogroup"` + `aria-label`; `input type="radio"` с общим `name` + `label for`; не более одного `checked` | `component_a11y_matrix[radio_group]` |
| `select` | `div` (wrapper `flora-ui-field`) | wrapper без `role`; `label for` → `select`; нативные `option value`; hint/error — как у `field` | `component_a11y_matrix[select]` |
| `skeleton` | `span` | `aria-hidden="true"` как декоративный placeholder; без `role` | `component_a11y_matrix[skeleton]` |
| `spinner` | `span` | `role="status"` + `aria-label`; кольцо — `span aria-hidden="true"` | `component_a11y_matrix[spinner]` |
| `stack` | `div` | без `role` и `aria-label`; layout-контейнер | `component_a11y_matrix[stack]` |
| `stat` | `div` | без `role`; значение и подпись — `span` внутри | `component_a11y_matrix[stat]` |
| `switch` | `label` | root без `role`; `input type="checkbox" role="switch"` + `name`; трек — `aria-hidden="true"`; видимая метка — `span` | `component_a11y_matrix[switch]` |
| `table` | `table` | без `role`; `caption`; заголовки — `th scope="col"`; ячейки — `td` | `component_a11y_matrix[table]` |
| `tabs` | `div` | контейнер без `role`; список — `role="tablist"` + `aria-label`; вкладки — `button role="tab"` + `aria-selected` + опциональный `aria-controls`; `tabindex` не эмитится | `component_a11y_matrix[tabs]` |
| `text` | `p` / `h1` / `h2` / `h3` | без `role`; уровень заголовка задаётся тегом | `component_a11y_matrix[text]` |
| `textarea` | `div` (wrapper `flora-ui-field`) | wrapper без `role`; `label for` → `textarea`; `rows`, `maxlength`; hint/error — как у `field` | `component_a11y_matrix[textarea]` |
| `toast` | `div` | `role="alert"` для `error`/`warning`, `role="status"` для `info`/`success`; title и message — `p` | `component_a11y_matrix[toast]` |
| `tooltip` | `span` | `role="tooltip"` + `id`; связь с хостом через `aria-describedby` задаёт вызывающая сторона | `component_a11y_matrix[tooltip]` |

## Границы матрицы

- Атрибуты, которых нет в `components.rs`, не перечислены: `aria-labelledby`, `aria-haspopup`, `aria-expanded`, `aria-owns`, `tabindex`, `aria-busy`. Их выставляет behaviour layer либо страница.
- `field`, `checkbox`, `select`, `textarea` описывают wrapper `div.flora-ui-field` как корень; ARIA-контракт формы живёт на вложенном контроле и его `label`.
- Root tag для `list` зависит от `ListProps.kind`; канонический sample использует `ol`, alternate-проверка не заведена, так как `ul` отличается только тегом.
