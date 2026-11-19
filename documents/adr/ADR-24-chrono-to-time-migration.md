# ADR-24 — chrono unmaintained: migration to `time`

- Статус: `accepted` (директива пользователя 2026-11-17; named architect/security confirmation — W0a-style sign-off pending)
- Реализация: **выполнена 2026-11-17** — `chrono` удалён из workspace и `sqlx`-feature; `cargo deny check` advisories ok
- Дата: 2026-11-17
- Владелец: архитектор экосистемы совместно с владельцем безопасности
- Related: `deny.toml` (`RUSTSEC-2026-0543`), [`ADR-21`](ADR-21-crypto-suite-pq-migration.md) (crypto maintenance precedent), [`p2-exit-checklist.md`](../plan/p2-exit-checklist.md)
- Связанные разделы: [`architecture.md`](../../architecture.md) §2.3; [`budgets.md`](../perf/budgets.md); [`implementation-plan.md`](../plan/implementation-plan.md)

## Контекст

`cargo deny check` на P2 exit падает:

```text
error[unmaintained]: chrono is unmaintained
ID: RUSTSEC-2026-0543
The chrono crate is unmaintained; all versions are affected.
Recommended alternatives: jiff, time
Solution: No safe upgrade is available!
```

`chrono` — прямая зависимость workspace (`Cargo.toml`), feature `sqlx/chrono` и десятки модулей (auth, content, messaging, users, music, notifications, verification, chat-organizer, economy, FIRA/FSA/FEP/FPP/FRC-интеграции, perf/baseline-утилиты). Advisory затрагивает все версии; patch-релиза нет. Оставлять красный `cargo deny` нельзя: это exit-гейт P2 и CI job `rust`.

Ограничения:

- Публичный HTTP-контракт и БД-схема заморожены; wire-форматы дат — ISO-8601 строки, менять их нельзя.
- `sqlx 0.9` поддерживает features `chrono` и `time`, но не `jiff`. `time 0.3.53` уже присутствует в lock транзитивно.
- `jiff` — современная альтернатива, но без интеграции `sqlx 0.9`; вводить её значило бы держать chrono/jiff-мост на DB-границе и не убрать chrono.
- `time` имеет детерминированные UTC-типы (`OffsetDateTime`, `UtcOffset::UTC`), `format_description`/`parsing` без ambient local-offset.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. `ignore` advisory в `deny.toml` | Ноль кода; гейт зелёный | Скрывает unmaintained-риск; нет owner/date-плана; противоречит security-политике |
| B. Миграция `chrono → time` | Maintained crate; sqlx-поддержка; убирает advisory | Массовая замена типов; форматирование/парсинг; риск регрессий в 61 крейте |
| C. Миграция `chrono → jiff` | Современный API | Нет sqlx 0.9 feature; chrono остаётся на DB-границе — advisory не уходит |
| D. Оставить красным | Честный сигнал | P2/P3 не закрываются; CI красный |

## Решение

**Вариант B: мигрировать на `time`.**

1. **Целевой тип:** `time::OffsetDateTime` для timestamp-ов; UTC-инвариант (`UtcOffset::UTC`) на границах БД/JSON. `time::Duration` вместо `chrono::Duration`.
2. **sqlx:** заменить feature `chrono` на `time`; `chrono` удаляется из workspace-зависимостей после миграции.
3. **Wire/БД не меняются:** JSON-даты остаются ISO-8601 строками; схема БД — `TIMESTAMPTZ`; миграции не требуются.
4. **Один стек в production:** без параллельного chrono/time в одном крейте; временное сосуществование допускается только в переходных коммитах, не в релизе.
5. **`jiff` не вводится** в rev 21.3; пересмотр — если `sqlx` добавит `jiff`-feature и `time` окажется недостаточен.

### План миграции (staged, каждый шаг — зелёный gate)

1. **Подготовка:** добавить `time` в `[workspace.dependencies]` с `std`, `formatting`, `parsing`, `serde`, `macros`; добавить `sqlx` feature `time` рядом с `chrono` (временно). `cargo check --workspace`.
2. **Ядро/FSCP:** `fscp-core`, `fscp-crypto`, `fscp-client` — заменить `chrono::DateTime<Utc>`/`Duration` на `time::OffsetDateTime`/`Duration` в парсинге/валидации (notification preview TTL, D2D/revoked timestamps, key backup). Векторы не редактировать; байты wire не меняются.
3. **Shared/утилиты:** `flora-shared`, `flora-migrate`, perf/baseline-крейты; `format_utc`-хелперы переводятся на `time::format_description::well_known::Rfc3339` с миллисекундами там, где это текущий wire.
4. **Модули Social:** auth, users, content, messaging, notifications, music, verification, chat-organizer — row-типы sqlx и JSON-сериализация; `sqlx::query_as` с `time`.
5. **Functional:** FIRA/FSA/FEP/FPP/FRC-интеграции и любой оставшийся `chrono`-импорт.
6. **Удаление:** убрать `chrono` из `[workspace.dependencies]` и `sqlx`-feature; `cargo tree -i chrono` пуст; `cargo deny check` зелёный; `cargo test --workspace`, `cargo clippy`, contract/vector gates.

### Гейты

- `cargo deny check` — advisories ok (RUSTSEC-2026-0543 исчезает вместе с chrono).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- `documents/test-vectors/**` byte-identical; `contract-schema`/`schema-diff` без изменений.
- `cargo tree -i chrono` — пустой вывод.
- Никаких изменений wire-форматов дат, схемы БД, публичного HTTP-контракта.

## Последствия

- `cargo deny` перестаёт быть блокером P2/P3; unmaintained-риск снят.
- Массовая, но механическая замена типов; основной риск — форматирование/парсинг дат и sqlx row-типы.
- `time` feature `local-offset` не включается (детерминизм); все timestamp-ы UTC.
- `jiff` остаётся кандидатом на будущее; пересмотр — при появлении `sqlx`-интеграции.

## Пересмотр

Триггеры: `time` получает unmaintained/CVE без patch; `sqlx` добавляет `jiff`-feature и продукт требует `jiff`; chrono возвращается в maintenance с официальным заявлением. Пересмотр — отдельным ADR, не молчаливым изменением `deny.toml`.
