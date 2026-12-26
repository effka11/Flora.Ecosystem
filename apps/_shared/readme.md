# _shared — host-side библиотеки

`apps/_shared/*` — host-side библиотеки и платформенные адаптеры. Это не продукты и не shells: `apps/* → apps/_shared/*` разрешено, обратное — нет; бизнес-логики здесь нет ([`architecture.md`](../../architecture.md) §10.1).

## Логический split

```
apps/_shared/
  server/          # axum shell + generated schema
  ui/              # flora-ui (DOM/browser)
```

- `server/` — канонический путь shell: `apps/_shared/server`, без промежуточного `web/`. Подробнее — [`server/readme.md`](server/readme.md).
- `ui/` — место `flora-ui` (DOM/browser-specific). Подробнее — [`ui/readme.md`](ui/readme.md).

## Что не создаётся

| Путь | Почему |
| --- | --- |
| `apps/_shared/web` | канонический путь shell — `apps/_shared/server`; промежуточный `web/` не вводится |
| `apps/_shared/desktop` | Desktop reserved: не разрабатывается до future ADR ([`ADR-22`](../../documents/adr/adr_22_platform_ui_substrates.md); [`ADR-17`](../../documents/adr/adr_17_desktop_product_start.md) — deferred) |
| `apps/_shared/tokens` | единственный token-крейт — `libs/flora_tokens` (P4-1a); package/path `apps/_shared/tokens` не существует |

## Статус

P4-1a/P4-2a: крейты существуют — `ui/` (`flora-ui`, scaffold components) и `server/` (`flora-shell`, shell substrate + thin binaries). Токены — `libs/flora_tokens`. Production cutover пока не включён: текущие front-door — `apps/web`/`apps/gov`. Для релиза `0.16.0` cutover Social web на `apps/social_web` обязателен — гейт в [`documents/ecosystem/release.md`](../../documents/ecosystem/release.md#0160--social-web-на-leptos-обязательное-условие-релиза).

Физический `git mv` существующих путей выполняется только по записанному ADR-исключению с измеренным path churn (evidence/owner/date), блокирующим W0b; без исключения P1-9 создаёт только skeleton.

## Ссылки

- [`architecture.md`](../../architecture.md) — §2.0 (продуктовая топология, shell vs product)
- [`architecture.md`](../../architecture.md) — §10.1 (инвентарь крейтов и границы `apps/_shared/*`)
- [`documents/plan/w0b_scaffold_plan.md`](../../documents/plan/w0b_scaffold_plan.md) — §2 (каноническая структура и non-goals)
