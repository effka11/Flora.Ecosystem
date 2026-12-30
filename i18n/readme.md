# i18n — ICU MessageFormat 1 subset

**Статус:** scaffold P4-1a (W6b). SoT: ICU MessageFormat 1 subset; числа/даты/валюты — platform formatters; fallback `ru → en`; missing key — build failure.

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

- Путь: `i18n/<locale>/<file>.json`: `common.json` (web-шелл) и `mobile.json` (строки mobile, namespace `mobile.*`); плоские ключи вида `common.save`, `mobile.chat.empty`.
- Генератор читает все `i18n/<locale>/*.json`, сортируя файлы; дубль ключа между файлами одной локали — ошибка.
- Локали: `en`, `ru`, `ar` (parity scaffold P4-1a).
- Parity (`cargo test -p flora-tokens`, `cargo test -p flora-ui`, JUnit `:core:ui:testDebugUnitTest`): по объединённому каталогу одинаковый набор ключей, одинаковые placeholder-имена, обязательные CLDR-категории для plural/selectordinal — `en {one, other}`, `ru {one, few, many, other}`, `ar {zero, one, two, few, many, other}`.
- `ru` сохраняет точные текущие строки mobile-кода; `en`/`ar` — переводы того же набора ключей.
- Fallback `ru → en` (рендерится по английским правилам plural); missing key/placeholder, non-numeric plural — ошибка, не пустая строка.
- RTL/long strings — G2/M1 gates; scaffold фиксирует key/placeholder/plural parity.

## Codegen

- `libs/flora_tokens/generated/i18n_keys.rs` — typed key constants + `LOCALES`/`ALL_KEYS`; генерируется из объединённых каталогов.
- `libs/flora_tokens/generated/i18n_keys.kt` — те же константы для Kotlin: object `FloraI18nKeys`, package `social.flora.i18n`.
- `libs/flora_tokens/generated/i18n_keys.swift` — те же константы для Swift: enum `FloraI18nKeys`; имена зеркалят `i18n_keys.rs`.
- Rучные правки generated-файлов запрещены: drift-тест сравнивает `i18n_keys.rs`, `i18n_keys.kt`, `i18n_keys.swift` (а также CSS и design Rust) с регенерацией.
- Регенерация: `cargo run -p flora-tokens --bin flora-tokens-generate`.
- Native consumer: Kotlin-форматтер живёт в `apps/mobile/android/core/ui` (package `social.flora.i18n`: `FloraI18n`, `FloraI18nLoader`, `FloraI18nKeys`); iOS/Swift-рантайм — отдельная волна.
- Runtime-форматтер — `flora-ui::i18n` (P4-1b, 2026-11-22): plain text, `{name}`, `plural`, `selectordinal`, `offset`, `#`, fallback `ru -> en`; `#` — структурный `MessagePart::Pound`, а не текст; печатает effective-число (`value - offset`). Kotlin-форматтер зеркалит эту семантику, включая CLDR-правила и ошибки.
- Parity-фикстура `i18n/parity_samples.json` (plain, placeholders, plural 0/1/2/5/21/1.5, selectordinal, offset/`#`, fallback, ошибки) проверяется Rust-тестом `apps/_shared/ui/tests/i18n_parity_fixture.rs` и Kotlin JUnit-тестом `:core:ui`.
- Каталоги и ключи остаются host-neutral `libs/flora_tokens`.
- Runtime не исполняет пользовательские format strings: сообщения парсятся из checked-in каталогов; неподдерживаемая конструкция — ошибка сборки/парсинга.

## Владельцы

Роли по choice 42: web + mobile + design. Human-подписи в scaffold не подделываются: P4-1a фиксирует список конструкций и parity-тесты; signed review нового языка — отдельный human-гейт.
