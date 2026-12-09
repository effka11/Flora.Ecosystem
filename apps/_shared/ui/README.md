# ui — flora-ui

Крейт `flora-ui` (owner — `apps/_shared/ui`): DOM/browser-specific UI. Крейт остаётся в `apps`, потому что зависит от `flora-tokens` и web-sys; `libs/` — host-neutral ([`next_architecture.md`](../../../next_architecture.md) §10.1; [`pre_execution_decisions.md`](../../../documents/plan/pre_execution_decisions.md) §7).

## Статус

P4-1a: scaffold-крейт и регистрация есть.

| Что | Пункт плана | Статус |
| --- | --- | --- |
| `flora-ui` scaffold: CSP-safe `StyleProps`, компоненты Button/Text/Card/Stack, token-константы | P4-1a | сделан |
| регистрация крейта в `tools/architecture.toml` + substrate `leptos` + red fixture второго framework | P4-1a | сделан |
| полный набор компонентов и Leptos view-layer | P4-1b | частично: Button/Text/Card/Stack/Link/List/Form/Field/HiddenInput/Textarea/Select/Checkbox/Badge/Avatar/Skeleton/Divider/Spinner/EmptyState/Chip/Alert/Pagination/Stat/Table/Breadcrumbs/Progress/Tabs/Tooltip/Dialog/Menu/RadioGroup/Switch/Toast + SSR/hydrate; full Tier 1 остаётся |
| i18n runtime-форматтер | P4-1b | сделан (2026-11-22) |

UI substrate один — Leptos; второй framework-крейт запрещён `[[edge_ban]]` в `tools/architecture.toml` без записанного решения framework spike ([`ADR-23`](../../../documents/adr/adr_23_framework_contingency.md)). Токены — не здесь: единственный token-крейт `libs/flora_tokens` (P4-1a). Shell — [`../server/README.md`](../server/README.md).

## Ссылки

- [`../README.md`](../README.md) — split `apps/_shared`, не создаваемые пути
- [`documents/plan/implementation_plan.md`](../../../documents/plan/implementation_plan.md) — §7 (P4-1a, P4-1b)
- [`design/README.md`](../../../design/README.md), [`i18n/README.md`](../../../i18n/README.md) — SoT и закрытый MF1-список
