# server — shared Rust shell

Канонический путь shell — `apps/_shared/server`. Промежуточного `web/` нет: `apps/_shared/web/server` не создаётся.

Крейт `flora-shell` — host-side библиотека: `apps/* → apps/_shared/server` разрешено, обратное — нет; бизнес-логики здесь нет ([`next-architecture.md`](../../../next-architecture.md) §10.1).

## Статус

P4-2a foundation: крейт и thin binaries есть; production cutover **не включён** — текущий front-door остаётся `apps/Web`/`apps/Gov`.

| Что | Пункт плана | Статус |
| --- | --- | --- |
| generated `shell-contract`/`bff-contract` schema (`artifacts/contracts/{shell,bff}` → `schema/`) | P1-6 | сделан |
| `ShellPolicy`, cookies/CSRF/CSP baseline, header hygiene | P4-2a | сделан |
| listener/route partition (`public`/`_internal`), `UpstreamContext` key ring + rotation, `/_internal/keys/upstream` | P4-2a | сделан |
| epoch-check re-home `/api/fscp/epoch-check` → `flora-api /_internal/fscp/epoch-check` (same-origin + CSRF + rate-limit + session Bearer) | P4-2a | сделан |
| thin binaries `apps/social-web/server`, `apps/gov-web/server` (`--check` smoke) | P4-2a | сделан |
| final `form_token`/`RenderContext` schema (P0-D10/P0-D11) | P4-2a | **отложен**: human-решения в конце плана; `RenderContext` с form token отклоняется |
| full Next.js upstream proxy/rewriter, auth-edge cutover | P4-3 | не начат |

`flora-ui` и токены сюда не попадают: UI — [`../ui/README.md`](../ui/README.md), единственный token-крейт — `libs/flora-tokens` (P4-1a).

## Локальный запуск (scaffold)

```sh
cargo run -p social-web-server -- --check      # policy summary, без listener
cargo run -p social-web-server                 # public 127.0.0.1:8081
SHELL_INTERNAL_LISTEN=127.0.0.1:9081 cargo run -p social-web-server
```

Env: `SHELL_PUBLIC_ORIGIN`, `FLORA_API_INTERNAL_BASE`, `SHELL_FORM_TOKEN_TTL_SECONDS`, `SHELL_EPOCH_CHECK_LIMIT`, `SHELL_LISTEN`, `SHELL_INTERNAL_LISTEN`, `SHELL_UPSTREAM_KID`, `SHELL_UPSTREAM_SEED` (hex; иначе генерируется in-process). Dev session store пуст без `SHELL_DEV_SESSION_ID` + `SHELL_DEV_ACCESS_TOKEN`; секреты не печатаются.

## Ссылки

- [`schema/README.md`](schema/README.md) — сгенерированные контракты shell/bff
- [`../README.md`](../README.md) — split `apps/_shared`, не создаваемые пути
- [`documents/security/web-upstream-trust.md`](../../../documents/security/web-upstream-trust.md) — контексты/форма/header hygiene
- [`documents/security/csp.md`](../../../documents/security/csp.md) — CSP baseline
