# i18n — ICU MessageFormat 1 subset

**Статус:** scaffold P4-1a (W6b). SoT выбран решением `choice-42` в [`w0a-decision-record.md`](../documents/plan/w0a-decision-record.md) (2026-11-15): ICU MessageFormat 1 subset; числа/даты/валюты — platform formatters; fallback `ru → en`; missing key — build failure.

## Закрытый список конструкций MF1 (P4-1a freeze)

Разрешено **только** перечисленное; всё остальное — ошибка парсера/сборки.

| Конструкция | Синтаксис | Правила |
| --- | --- | --- |
| Plain text | любой текст | markup запрещён: символы `<` и `>` в сообщении недопустимы |
| Placeholder | `{name}` | `name` — `[A-Za-z_][A-Za-z0-9_]*`; значение подставляет платформа |
| Plural | `{var, plural, offset:N? cases…}` | `cases` — `=N` и/или CLDR-категории `zero`, `one`, `two`, `few`, `many`, `other`; `other` обязателен |
| Selectordinal | `{var, selectordinal, offset:N? cases…}` | те же категории; `other` обязателен |
| Plural number | `#` | допустим только внутри case-текста `plural`/`selectordinal`; заменяется числом |

Запрещено:

- `select` — вместо него генерируются per-case keys (typed selector);
- `number`, `date`, `time`, `spellout`, `ordinal`-типы в сообщении — форматирование выполняет платформа;
- вложенный markup, raw HTML, экранирование через `'` (апостроф — обычный текст);
- неизвестные категории, пустые case-тела, дубли селекторов, отсутствие `other`.

## Каталоги

- Путь: `i18n/<locale>/<namespace>.json`; плоские ключи вида `common.save`.
- Локали: `en`, `ru`, `ar` (parity scaffold P4-1a).
- Parity (`cargo test -p flora-tokens`): одинаковый набор ключей, одинаковые placeholder-имена, обязательные CLDR-категории для plural — `en {one, other}`, `ru {one, few, many, other}`, `ar {zero, one, two, few, many, other}`.
- Fallback `ru → en`; missing key — build failure (проверяется parity-тестом).
- RTL/long strings — G2/M1 gates; scaffold фиксирует только key/plural parity.

## Codegen

- `libs/flora-tokens/generated/i18n_keys.rs` — typed key constants + `LOCALES`/`ALL_KEYS`; генерируется из каталогов.
- Ручные правки generated-файлов запрещены: drift-тест сравнивает файл с регенерацией.
- Регенерация: `cargo run -p flora-tokens --bin flora-tokens-generate`.
- Runtime-форматтер — `flora-ui` (P4-1b); каталоги и ключи — host-neutral `libs/flora-tokens`.

## Владельцы

Роли по choice 42: web + mobile + design. Human-подписи в scaffold не подделываются: P4-1a фиксирует список конструкций и parity-тесты; signed review нового языка — отдельный human-гейт.
