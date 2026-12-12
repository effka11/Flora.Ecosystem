# i18n — ICU MessageFormat 1 subset

**Статус:** scaffold P4-1a (W6b). SoT выбран решением `choice-42` в [`w0a_decision_record.md`](../documents/plan/w0a_decision_record.md) (2026-11-15): ICU MessageFormat 1 subset; числа/даты/валюты — platform formatters; fallback `ru → en`; missing key — build failure.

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

- `libs/flora_tokens/generated/i18n_keys.rs` — typed key constants + `LOCALES`/`ALL_KEYS`; генерируется из каталогов.
- `libs/flora_tokens/generated/i18n_keys.kt` — те же константы для Kotlin: object `FloraI18nKeys`, package `social.flora.i18n`.
- `libs/flora_tokens/generated/i18n_keys.swift` — те же константы для Swift: enum `FloraI18nKeys`; имена зеркалят `i18n_keys.rs`.
- Ручные правки generated-файлов запрещены: drift-тест сравнивает `i18n_keys.rs`, `i18n_keys.kt`, `i18n_keys.swift` (а также CSS и design Rust) с регенерацией.
- Регенерация: `cargo run -p flora-tokens --bin flora-tokens-generate`.
- Native consumer (Gradle/Xcode-подключение, runtime-форматтер на Kotlin/Swift) — отдельная волна P7-4b (W9d).
- Runtime-форматтер — `flora-ui::i18n` (P4-1b, 2026-11-22): plain text, `{name}`, `plural`, `selectordinal`, `offset`, `#`, fallback `ru -> en`; `#` — структурный `MessagePart::Pound`, а не текст. Каталоги и ключи остаются host-neutral `libs/flora_tokens`.
- Runtime не исполняет пользовательские format strings: сообщения парсятся из checked-in каталогов; неподдерживаемая конструкция — ошибка сборки/парсинга.

## Владельцы

Роли по choice 42: web + mobile + design. Human-подписи в scaffold не подделываются: P4-1a фиксирует список конструкций и parity-тесты; signed review нового языка — отдельный human-гейт.
