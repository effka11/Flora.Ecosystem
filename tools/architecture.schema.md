# `tools/architecture.toml` — schema and ownership

**Статус:** schema + registry; файл читают оба потребителя — генератор [`architecture_docs.py`](architecture_docs.py) (P1-7) и валидатор [`validate-architecture-rust.ps1`](validate-architecture-rust.ps1) (P1-8). Plan item **P0-E5** (`documents/plan/implementation-plan.md` §3.3), W0a item 24.

**Владелец данных:** `architect`. **Владелец генератора:** `architect` (поле `[generator].owner`).

**Нормативная база:** [`pre-execution-decisions.md`](../documents/plan/pre-execution-decisions.md) §6 (TOML — единственный источник графа/owner/edges/ABI/status), [`status-matrix.md`](../documents/plan/status-matrix.md) (статусы решений, SoT до W0b), [`architecture.md`](../architecture.md) §2.3 (границы), [`next-architecture.md`](../next-architecture.md) §10.1 (генерируемая таблица), [`legacy-state-migration.md`](../documents/security/legacy-state-migration.md) §2 (`state_kind` names).

## Граница ответственности

| Что | Кто и когда |
| --- | --- |
| Схема + baseline registry + registry решений + `state_kinds` | **P0-E5** (этот файл, сейчас) |
| Генерация §10.1 `next-architecture.md`, `status-matrix.md`, mermaid edge list | **P1-7**, `owner = architect` |
| Чтение файла валидатором (`validate-architecture-rust.ps1`) + red/green fixtures | **P1-8** |
| Drift CI job `architecture-docs` | **P1-7** (job), **P1-10** (wiring) |
| Регистрация крейтов Flora.Client / `libs/*` / `apps/_shared/*` | item, который создаёт крейт (plan §0 rule 12) |

TOML — единственный источник для обоих потребителей. [`architecture_docs.py`](architecture_docs.py) (P1-7) генерирует §10.1.1 `next-architecture.md` (реестр крейтов + mermaid-список рёбер) и реестр решений `status-matrix.md`; [`validate-architecture-rust.ps1`](validate-architecture-rust.ps1) (P1-8) берёт из файла `[[crate]]`, `[allowed_edges]` и `[flora_client_adjacency]`. Drift ловит CI job `architecture-docs`.

## Верхний уровень

| Секция | Тип | Назначение |
| --- | --- | --- |
| `[meta]` | table | версия схемы, дата, ревизия, владелец, нормативные источники |
| `[generator]` | table | владелец/статус генератора и список целей |
| `[[product]]` | array of tables | продукты (host + App + Functional) |
| `[[crate]]` | array of tables | каждый workspace-крейт ровно один раз |
| `[allowed_edges]` | table | разрешённые направления по категориям |
| `[[edge_ban]]` | array of tables | явные запреты (категория → категория / категория → крейт) |
| `[flora_client_adjacency]` | table | per-crate adjacency Flora.Client (active с P1-7; `crates` — quoted keys) |
| `[abi.<name>]` | table | ABI-контракты; сейчас только `bridge` |
| `[[state_kind]]` | array of tables | реестр client-state kinds |
| `[[decision]]` | array of tables | реестр решений (ADR + choices) |
| `[[forbidden_crates]]` | array of tables | пути, которые запрещено создавать |

## `[meta]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `schema_version` | integer | да | версия этой схемы; несовпадение — ошибка потребителя |
| `recorded` | string `YYYY-MM-DD` | да | дата записи baseline |
| `revision` | string | да | ревизия target (`rev 21.3`) |
| `owner` | string (роль) | да | владелец данных |
| `status` | string | да | `baseline-existing-crates` / `complete` |
| `normative_sources` | array of string | да | пути, из которых выведены данные |

## `[generator]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `owner` | string (роль) | да | владелец генератора |
| `status` | string | да | `schema-only` → `implemented` |
| `implementation_item` | string | да | item, который реализует генератор (`P1-7`) |
| `drift_ci_job` | string | да | CI job, падающий на drift (`architecture-docs`) |
| `targets` | array of string | да | что генерируется |

## `[[product]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `id` | string | да | стабильный id (`Flora.Social`, `FSCP`, `host`) |
| `kind` | enum `host \| app \| functional` | да | тип продукта (`architecture.md` §1.1) |
| `owner` | string (роль) | да | владелец продукта |
| `dirs` | array of string | да | корневые каталоги |
| `note` | string | нет | уточнение (например, `fgce` — только bindings) |

## `[[crate]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `name` | string | да | имя пакета из `cargo metadata` |
| `path` | string | да | путь к каталогу крейта от корня репо |
| `category` | enum (ниже) | да | категория границ; определяет `allowed_edges` |
| `product` | string | да | `[[product]].id` |
| `owner` | string (роль) | да | владелец крейта |
| `platform` | enum `host \| portable \| wasm \| mobile` | да | целевая платформа |
| `status` | enum `existing \| planned` | да | `planned` — только с `item` |
| `note` | string | нет | уточнение |

**`category` enum:** `api`, `shared`, `migrate`, `backend-tooling`, `parity`, `infrastructure`, `product`, `module-root`, `module-contracts`, `functional-kernel`, `functional-contracts`, `functional-runtime`, `functional-client`, `libs`, `apps-shared`, `apps-host`.

Категории совпадали с `Get-CrateCategory` в [`validate-architecture-rust.ps1`](validate-architecture-rust.ps1) на дату P0-E5: P1-8 перенёс данные в TOML без переклассификации — теперь категории читаются отсюда.

## `[allowed_edges]`

Ключ — категория-источник, значение — массив разрешённых категорий-целей.

- `own-crypto` — специальное значение: собственный крейт `<module>-crypto`.
- Пустой массив — крейту этой категории внутренние зависимости запрещены (`shared`).
- Категория, отсутствующая в таблице, — ошибка схемы.

## `[[edge_ban]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `from_categories` | array of string | да | источник запрета |
| `to_categories` | array of string | нет | запрещённые категории-цели |
| `to_crates` | array of string | нет | запрещённые крейты (внешние или внутренние) |
| `reason` | string | да | почему запрещено |
| `note` | string | нет | зафиксированное исключение |

`to_categories` и `to_crates` вместе покрывают оба случая; хотя бы одно поле обязательно.

## `[flora_client_adjacency]`

Per-crate adjacency семейства Flora.Client (`next-architecture.md` §8.1). С P1-7 — `status = "active"`: значения перенесены в `[flora_client_adjacency.crates]` из реализации валидатора, `source` указывает на неё; P1-8 читает таблицу из этого файла.

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `status` | enum `planned \| active` | да | `active` — таблица перенесена и используется генератором/валидатором |
| `implementation_item` | string | да | item, который активировал таблицу (`P1-7`) |
| `source` | string | да | исходная реализация (adjacency в валидаторе) |
| `crates` | table | да | quoted key — имя крейта; значение — массив разрешённых внутренних зависимостей. Перечисляются и будущие крейты Flora.Client: `[[crate]]`-строку добавляет item, который создаёт крейт |

## `[abi.<name>]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `name` | string | да | имя ABI (`bridge_abi_version`) |
| `status` | enum `planned \| active \| retired` | да | состояние |
| `item` | string | да | item, который вводит ABI |
| `contract_crate` | string | да | крейт-владелец контракта |
| `note` | string | нет | границы (например, «ABI envelope only») |

## `[[state_kind]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `kind` | string | да | значение envelope `kind`; имена — из `legacy-state-migration.md` §2 |
| `owner` | string (роль) | да | доменный владелец kind |
| `strategy` | enum `import \| discard \| rebuild` | да | стратегия миграции |
| `item` | string | да | волна/задача, которая вводит поведение |
| `status` | string | да | `existing-legacy` / `active` / `retired` |

## `[[decision]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `id` | string | да | `ADR-NN` или `choice-NN`; уникален |
| `status` | enum `accepted \| proposed \| superseded \| deferred` | да | статус решения |
| `superseded_by` | string | только для `superseded` | чем заменено |
| `recorded` | string `YYYY-MM-DD` | нет | дата записи |
| `owner` | string (роль) | да | владелец решения |
| `source` | string | да | канонический путь (+ `#section`) |
| `note` | string | нет | ограничения (например, «waiver not allowed») |

Статусы не «решаются» в этом файле: они зеркалят `status-matrix.md` и front matter ADR. Расхождение — drift, его ловит `architecture-docs` (P1-7).

## `[[forbidden_crates]]`

| Поле | Тип | Обязательно | Смысл |
| --- | --- | --- | --- |
| `path` | string | да | запрещённый путь или имя крейта |
| `reason` | string | да | почему |
| `decision` | string | да | decision id, задающий запрет |

## Инварианты

| # | Инвариант | Проверка | Item |
| --- | --- | --- | --- |
| I1 | каждый workspace-крейт присутствует ровно один раз | сверка с `cargo metadata --no-deps` | P1-8 |
| I2 | `name` уникален; `path` уникален | скрипт + CI | P1-8 |
| I3 | `path` существует на диске | скрипт | P1-8 |
| I4 | `owner`, `category`, `platform`, `status` непусты и из enum | схема | P1-8 |
| I5 | `product` ссылается на существующий `[[product]].id` | схема | P1-8 |
| I6 | все `[[decision]].id` уникальны, `source` существует | скрипт | P1-8 |
| I7 | все `[[state_kind]].kind` уникальны | скрипт | P1-8 |
| I8 | `[[crate]].status = "planned"` имеет `item` | схема | P1-8 |
| I9 | `[allowed_edges]` не содержит циклов по категориям, запрещённых `[[edge_ban]]` | генератор | P1-7 |

Инварианты I1–I6 и I8 проверяются автоматически в [`architecture_docs.py`](architecture_docs.py) на каждом `--check` (drift CI job `architecture-docs`); I7 и I9 — ревью при изменении файла.

## Правила изменения

1. Новый крейт регистрируется **в том же item**, который его создаёт (plan §0 rule 12): `[[crate]]` + `[[product]]` (если новый продукт) + adjacency + перегенерация таблиц + drift/red fixture.
2. Смена статуса решения — только через `status-matrix.md`/ADR; этот файл догоняется генератором.
3. Генерируемые markdown-таблицы руками не правятся: они между маркерами `<!-- BEGIN GENERATED:... -->`.
4. Desktop-пути не добавляются: они перечислены в `[[forbidden_crates]]` и снимаются только новым ADR после `W7c`/`W9e`.

## Чего в файле ещё нет

- Flora.Client-крейтов (`flora-client-*`), `libs/*`, `apps/_shared/*` — их создаёт P1 → регистрация в P1-7/P4-1a/P4-2a.
- Полного bridge-контракта — только ABI-envelope (`[abi.bridge]`, P7-1a).
