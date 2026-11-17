# server — shared axum shell (placeholder)

Канонический путь shell — `apps/_shared/server`. Промежуточного `web/` нет: `apps/_shared/web/server` не создаётся.

Здесь появятся axum-Rust shell и сгенерированная `schema`. Это host-side библиотека: `apps/* → apps/_shared/server` разрешено, обратное — нет; бизнес-логики здесь нет ([`next-architecture.md`](../../../next-architecture.md) §10.1).

## Статус

Крейта нет: `Cargo.toml`, workspace member и axum-код появляются в P4-2a. Уже существует только сгенерированный слой контрактов — [`schema/README.md`](schema/README.md): `shell_contract.rs` и `bff_policy.rs` из SoT `artifacts/contracts/{shell,bff}`.

| Что | Пункт плана | Статус |
| --- | --- | --- |
| placeholder + `shell-contract`/`bff-contract` schema/codegen (`artifacts/contracts/{shell,bff}` → `schema/`) | P1-6 | сделан: SoT и checked-in codegen есть |
| shared shell-крейт + `pub mod schema`; thin binaries `apps/*/server`; `ShellPolicy` | P4-2a | не начат |
| финальные `form_token`/`RenderContext` (заменяют provisional P1-6) | P4-2a | не начат (после P0-D10/P0-D11) |

`flora-ui` и токены сюда не попадают: UI — [`../ui/README.md`](../ui/README.md), единственный token-крейт — `libs/flora-tokens` (P4-1a).

## Ссылки

- [`schema/README.md`](schema/README.md) — сгенерированные контракты shell/bff, регенерация, заметки для P4-2a
- [`../README.md`](../README.md) — split `apps/_shared`, не создаваемые пути
- [`architecture.md`](../../../architecture.md) — §2.0 (shell vs product)
- [`documents/plan/implementation-plan.md`](../../../documents/plan/implementation-plan.md) — §4 (P1-6), §7 (P4-2a)
