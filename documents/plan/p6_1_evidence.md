# P6-1 — Tier 1 `/login` (agent slice) — evidence

- **Дата:** 2026-11-23. **Пункт плана:** P6-1 (W7b2a1 non-chat Tier 1), первый вертикальный срез.
- **Статус:** реализовано в рабочем дереве; P6-1 **не закрыт** (остальные Tier 1 routes, per-route G1/G2, production cutover — следующие срезы).
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- **Вход:** HEAD `a14daf2` (`snake_case`, P6-0 закоммичен пользователем); рабочее дерево чистое. Production cutover, `apps/web`/`apps/gov`, route table, nginx и FSCP не трогались.

## Что сделано

| Часть | Изменение |
| --- | --- |
| Contracts | `flora-contracts-schema` генерирует Rust-copy auth DTO (`LoginRequest`/`LoginResponse`/`TwoFactorChallengeResponse`/…) в `products/flora_client/crates/flora_client_api_contracts/src/generated/auth.rs`; `flora-client-api-contracts` реэкспортирует их. Ручное зеркало DTO не вводилось. |
| Shell session | `apps/_shared/server/src/sessions.rs`: `MemorySessions` (opaque id → access/refresh, TTL 30 d, cap 100k, purge, `Debug` без токенов); `SessionStore::create_session` (default `None` = read-only store). |
| Auth upstream | `apps/_shared/server/src/auth_upstream.rs`: порт `AuthUpstream` + `ReqwestAuthUpstream` (`POST /api/auth/login`, timeout 5 s, body cap 64 KiB, redirects off); credential verdict (`400/401/403/429`) отделён от upstream-дефекта (`200` не по контракту, `5xx`, transport). |
| Form runtime | `apps/_shared/server/src/form_runtime.rs`: `FormFlowPort` (gate + anonymous limiter над одним `ReplayStore`); memory и Redis adapters. |
| Form token | В подписанные claims добавлен per-issuance `nonce`: два re-render'а в одну секунду больше не дают одинаковый single-use токен (иначе после неудачного входа форма получала уже потреблённый токен). Wrapper `FormToken`/wire-схема не менялись. |
| `/login` route | `apps/social_web/server/src/login.rs`: SSR-форма (`identifier`/`password`/optional `two_factor_code`), hidden form id/token/CSRF/honeypot; порядок same-origin → CSRF → anonymous rate limit → token binding → exact field set → min-fill → idempotency/single-use → auth; успех — `303 /feed` + `__Host-flora_refresh` (HttpOnly/Secure/SameSite=Strict, opaque session id) + ротация `__Host-flora_csrf`; отказ — `401` с повторным рендером и новым токеном; 2FA — форма с полем кода; upstream/стор недоступны — fail closed `503`. |
| View | `social::Route::Login`, `LoginContent`, `LoginRender` (render-only, **не** входит в hydration payload), `LoginErrorKind`; Leptos body через `flora-ui` Field/Form/HiddenInput/Button; `Active::None`. |
| i18n | `login.*` ключи en/ru/ar (13 текстов + rate-limit), `i18n_keys.rs` перегенерирован (53 ключа); parity-тест обновлён без ослабления. |
| Rollback | `routes::RouteFlags` + `SHELL_ROUTE_LOGIN` (`0`/`off`): `/login` не монтируется, путь остаётся за front door; `/feed`/`/profile`/`/rules` не зависят от флага. |
| Evidence tooling | `tools/p6_1/login_smoke.mjs`: stub `flora-api` + реальный shell + Chromium; success → cookies/redirect, signed-in redirect, rejected credentials, RTL, 0 console errors; скриншоты в `artifacts/p6-1/`. |

## Архитектурное решение

- **Один auth edge.** `/login` — SSR-only route shell'а. Hidden single-use token/CSRF — render-состояние, а не `data-flora-payload`; поэтому `/login` не гидрируется и loader-тег не вешается. Hydration формы — следующий срез P6-1.
- **DTO-граница.** `flora-shell`/`apps/social_web/server` не могут импортировать `flora-auth-contracts` (`module-contracts`). Клиентская поверхность `/api/auth/*` — generated copy в `flora-client-api-contracts` (`functional-contracts`), как уже сделано для feed/epoch-check; ручной mirror запрещён.
- **Сессия на сервере.** Cookie несёт только opaque id; токены не покидают shell. In-memory store — single-node/dev; shared Redis — prerequisite multi-instance/auth-edge cutover (residual).
- **Порядок формы — записанный контракт.** Anonymous rate limit стоит до проверки токена, single-use/idempotency — после verify, auth hop — только после `Proceed`; повторное использование токена отдаёт cached-ответ, а не вторую сессию.
- **Rollback без второго route table.** Флаг монтирования `/login`; выключенный route уходит в существующий front-door fallback.

## Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-client-api-contracts -p flora-shell -p social-web-view -p social-web-server -p flora-tokens` | ok (8 / 182 / 22 / 13 lib + integration / parity) |
| `cargo test --workspace` | ok (0 failed; DB/probe/bench ignored как раньше) |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2814 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; loader/router contract) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `node tools/doc_lint.mjs` | ok (132 файла, 0 broken/cross-doc) |
| `node tools/p5_3/hydration_e2e.mjs --out artifacts/p5-3` (после пересборки wasm) | Chromium/Firefox/WebKit pass; cold low-end — известный residual |
| `node tools/p6_1/login_smoke.mjs` | ok (2 auth attempts, screenshots) |

Браузер (Chromium): форма без `<script>`, ошибка — signal-цвет и `role="alert"`, успешный вход → `/feed` + HttpOnly/Secure session cookie, повторный `/login` → `/feed`, отказ не выдаёт сессию, `ar` — RTL.

## Residual

- Остальные Tier 1 non-chat routes (`/feed/compose`, `/profile` own, `/settings`, `/people`, `/notifications`) и real data loading — следующие срезы P6-1.
- Hydration формы (`/login` в route group) и `ClientCacheSnapshot` для authenticated routes. `/login` намеренно не гидрируется; client-router попадание на этот SSR-only route сейчас даёт читаемую форму + reported hydration error (ссылок на `/login` из гидрированных страниц пока нет) — следующий срез либо исключает SSR-only routes из router, либо переносит token-состояние в hydratable payload.
- Refresh/rotation/logout, shared Redis session store, KMS-backed form/session keys — auth-edge cutover/infra.
- `requiresProfileCompletion` пока ведёт на `/feed`; profile-setup redirect — отдельный срез.
- Per-route G1/G2 (INP/TBT/startup, axe/IME), dual-run Next.js ↔ Rust evidence на каждом route; production rollout — после G2 + P0-D9.
- Rate limit/ConnectInfo за доверенным прокси (client IP) — deployment decision.
- **P6-1 не закрыт; коммитов нет.**
