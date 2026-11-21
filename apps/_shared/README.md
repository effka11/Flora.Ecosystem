# _shared — host-side библиотеки

`apps/_shared/*` — host-side библиотеки и платформенные адаптеры. Это не продукты и не shells: `apps/* → apps/_shared/*` разрешено, обратное — нет; бизнес-логики здесь нет ([`next-architecture.md`](../../next-architecture.md) §10.1).

## Логический split

```
apps/_shared/
  server/          # axum shell + generated schema
  ui/              # flora-ui (DOM/browser)
```

- `server/` — канонический путь shell: `apps/_shared/server`, без промежуточного `web/`. Подробнее — [`server/README.md`](server/README.md).
- `ui/` — место `flora-ui` (DOM/browser-specific). Подробнее — [`ui/README.md`](ui/README.md).

## Что не создаётся

| Путь | Почему |
| --- | --- |
| `apps/_shared/web` | канонический путь shell — `apps/_shared/server`; промежуточный `web/` не вводится |
| `apps/_shared/desktop` | Desktop reserved: не разрабатывается до future ADR ([`ADR-22`](../../documents/adr/ADR-22-platform-ui-substrates.md); [`ADR-17`](../../documents/adr/ADR-17-desktop-product-start.md) — deferred) |
| `apps/_shared/tokens` | единственный token-крейт — `libs/flora-tokens` (P4-1a); package/path `apps/_shared/tokens` не существует |

## Статус

P4-1a/P4-2a: крейты существуют — `ui/` (`flora-ui`, scaffold components) и `server/` (`flora-shell`, shell substrate + thin binaries). Токены — `libs/flora-tokens`. Production cutover не включён: текущие front-door — `apps/Web`/`apps/Gov`.

Физический `git mv` существующих путей выполняется только по записанному ADR-исключению с измеренным path churn (evidence/owner/date), блокирующим W0b; без исключения P1-9 создаёт только skeleton.

## Ссылки

- [`architecture.md`](../../architecture.md) — §2.0 (продуктовая топология, shell vs product)
- [`next-architecture.md`](../../next-architecture.md) — §10.1 (инвентарь крейтов и границы `apps/_shared/*`)
- [`documents/plan/w0b-scaffold-plan.md`](../../documents/plan/w0b-scaffold-plan.md) — §2 (каноническая структура и non-goals)
