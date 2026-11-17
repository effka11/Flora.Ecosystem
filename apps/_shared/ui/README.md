# ui — flora-ui (placeholder)

Место крейта `flora-ui` (owner — `apps/_shared/ui`): DOM/browser-specific UI. Крейт остаётся в `apps`, потому что зависит от `flora-tokens` и web-sys; `libs/` — host-neutral ([`next-architecture.md`](../../../next-architecture.md) §10.1; [`pre-execution-decisions.md`](../../../documents/plan/pre-execution-decisions.md) §7).

## Статус

Кода нет: каталог содержит только этот README.

| Что | Пункт плана |
| --- | --- |
| `flora-ui` scaffold component set + регистрация крейта в `tools/architecture.toml` | P4-1a |
| полный набор компонентов | P4-1b |

UI substrate один — Leptos; второй framework-крейт запрещён без записанного решения framework spike ([`ADR-23`](../../../documents/adr/ADR-23-framework-contingency.md)). Токены — не здесь: единственный token-крейт `libs/flora-tokens` (P4-1a). Shell — [`../server/README.md`](../server/README.md).

## Ссылки

- [`../README.md`](../README.md) — split `apps/_shared`, не создаваемые пути
- [`documents/plan/implementation-plan.md`](../../../documents/plan/implementation-plan.md) — §7 (P4-1a, P4-1b)
