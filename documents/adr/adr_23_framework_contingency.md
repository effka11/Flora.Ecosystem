# ADR-23 — Framework contingency: Leptos primary, Dioxus within Rust UI substrate

- Статус: `accepted` (errata to ADR-22; W0a decision 2026-11-15; architect named confirmation pending as W0a sign-off)
- Дата: 2026-11-15
- Владелец: архитектор экосистемы совместно с владельцем Web
- Amends (частично): [`ADR-22`](adr_22_platform_ui_substrates.md) (framework selection), [`ADR-20`](adr_20_pre_execution_closure.md) §10 (framework spike)
- Related: [`ADR-18`](adr_18_rust_web_ui_committed.md), [`ADR-01`](adr_01_web_substrate.md)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §7.1, §13; [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md) §1; [`status_matrix.md`](../plan/status_matrix.md)

## Контекст

[`ADR-22`](adr_22_platform_ui_substrates.md) фиксирует Leptos как primary Web UI framework. [`ADR-20`](adr_20_pre_execution_closure.md) §10 допускает Dioxus как contingency после framework spike. Формулировки расходятся: ADR-22 называет Leptos, ADR-20 разрешает второй framework. Нужно снять неоднозначность, не меняя UI-субстрат и не выдавая contingency за параллельную реализацию.

## Решение

1. **Leptos — primary.** Web/Gov UI строится на Leptos в рамках accepted ADR-22; это не меняется.
2. **Dioxus — contingency** внутри того же Rust UI substrate (ADR-23 accepted 2026-11-15). Dioxus не является вторым UI-субстратом, вторым runtime или параллельной реализацией.
3. **Активация — только записанным решением framework spike** (ADR-20 §10): hard fail Leptos по формам/router/i18n-RTL/a11y/focus/design system/testing/hot reload/dev velocity, evidence в spike note, owner/date. Решение фиксируется в `status-matrix` и `transition.md`.
4. **Superseding ADR не требуется** для перехода Leptos → Dioxus в рамках того же Rust UI substrate. Переход к TS/React UI, WebView Mobile UI или иному substrate — только superseding ADR.
5. **ADR-22 не редактируется in-place.** Это errata-ADR по образцу [`ADR-07`](adr_07_shell_errata.md); после acceptance он читается вместе с ADR-22.

## Последствия

- Статус Dioxus определён: contingency, а не committed framework; параллельная реализация запрещена.
- Framework spike остаётся обязательным; его результат — единственный триггер перехода.
- `status-matrix`, `target-summary`, `transition`, `stage2b_rust_ui.md` ссылаются на ADR-23; при переходе на Dioxus обновляются framework-поля, но ADR-22 остаётся accepted.
- Если продуктовая сторона считает framework частью committed product decision, вместо errata потребуется superseding ADR; это фиксируется в W0a record.

## Пересмотр

Триггеры: framework spike hard fail Leptos; изменение продуктового требования к Web UI; появление зрелого Rust UI framework с a11y/IME/SEO; смена UI-субстрата. Пересмотр — W0a и после G1/G2. ADR-23 accepted 2026-11-15 (W0a); Leptos остаётся committed по ADR-22, Dioxus — approved contingency.
