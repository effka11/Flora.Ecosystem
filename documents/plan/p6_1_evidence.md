# P6-1 — Tier 1 auth slices — evidence

- **Дата:** 2026-11-23. **Пункт плана:** P6-1 (W7b2a1 non-chat Tier 1).
- **Статус:** реализовано в рабочем дереве; P6-1 **не закрыт** (остальные Tier 1 routes, per-route G1/G2, production cutover — следующие срезы).
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- **Вход:** HEAD `a14daf2` (`snake_case`, P6-0 закоммичен пользователем) для `/login`; `58d1292` (`p6-1`) для slice P6-1b. Production cutover, `apps/web`/`apps/gov`, route table, nginx и FSCP не трогались.

## Slice P6-1 — `/login` (2026-11-23)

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
- Hydration формы (`/login` в route group) и `ClientCacheSnapshot` для authenticated routes. `/login` намеренно не гидрируется; клиент-роутер больше не пытается его адоптировать (SSR-only payload, P6-1b) — попадание на этот маршрут — native navigation с читаемой формой. Перенос token-состояния в hydratable payload не планируется.
- Refresh/rotation/logout — закрыты в P6-1b (ниже). Остаётся shared Redis session store и KMS-backed form/session keys — auth-edge cutover/infra.
- `requiresProfileCompletion` пока ведёт на `/feed`; profile-setup redirect — отдельный срез (нужен `/profile` own).
- Per-route G1/G2 (INP/TBT/startup, axe/IME), dual-run Next.js ↔ Rust evidence на каждом route; production rollout — после G2 + P0-D9.
- Rate limit/ConnectInfo за доверенным прокси (client IP) — deployment decision.

## Slice P6-1b — session lifecycle + SSR-only `/login` (2026-11-23)

- **Вход:** HEAD `58d1292`; рабочее дерево чистое. `/feed` SSR-фикстура, login route и view не переписывались; production cutover/G2 не трогались.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).

### Что сделано

| Часть | Изменение |
| --- | --- |
| `SessionStore` | Новые порты `tokens`/`rotate_if_current`/`remove_session`. Ротация — compare-and-swap по текущему refresh-токену: два параллельных refresh не устанавливают одну семью дважды. Read-only stores (дефолты) остаются валидны и падают closed. |
| `AuthUpstream` | `refresh` → `POST /api/auth/refresh` (`RefreshOutcome`: Success/Rejected/Unavailable; `200` не по контракту — Upstream-дефект); `logout` → `POST /api/auth/logout` с Bearer (`401/403` = upstream-сессия уже мертва, это успех). Body cap/timeout/redirect-off — как у login. |
| `session_guard` | Единственный refresh-путь: живой access (зазор 30 s) — без upstream; истёкший/пустой access — rotate; `400/401/403` — сессия удаляется (`Unauthenticated`); недоступность/контракт — сессия сохраняется (`Unavailable`); `expiresAt` парсится как RFC 3339. Проигранная гонка ротации использует пару победителя; stale-отказ не убивает уже ротированную сессию. |
| `/login` | Session record хранит `expiresAt`; signed-in проверяется по живой сессии, а не по access-токену (истёкший, но refreshable вход не сбрасывает на форму). |
| `/logout` | Same-origin + CSRF (hydrated-заголовок или no-JS hidden field), upstream-revoke best effort с текущим (при необходимости обновлённым) access-токеном; локальная сессия удаляется **всегда**, обе `__Host-` cookies стираются, `Clear-Site-Data: "cookies", "storage"`, `303 /login`, `no-store`. Без сессии идемпотентен; без upstream — тоже. |
| SSR-only `/login` | `HydrationAttributes::ssr_only()`; пустые payload/signature не рендерятся (`data-flora-payload`/`data-flora-view` отсутствуют). Клиент-роутер уже имеет fallback «нет payload → native navigation», поэтому hydration error на SSR-only маршруте исчезает без переноса single-use token-состояния в payload. |

### Архитектурное решение

- **Один auth edge, один refresh.** Браузер не обновляет токены: cookie — opaque id, refresh-токен не покидает shell, в native hot path второго store нет. CAS-ротация не требует per-session lock и корректна на нескольких инстансах при shared store.
- **Fail closed без потери сессии.** Недоступный upstream и нарушение контракта не разлогинивают пользователя и не отдают данные: маршрут обязан ответить `503`. Разлогинивает только явный отказ refresh-эндпоинта или logout.
- **Logout не блокируется upstream.** Локальный teardown и стирание cookie выполняются всегда; revoke — best effort (upstream-сессия истечёт сама). Это соответствует «logout должен работать всегда».

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-shell` | 199 passed (новые: `session_guard` 11, `auth_upstream` refresh/logout 4, `sessions` rotation/removal 4) |
| `cargo test -p social-web-server` | 18 lib (logout 5, login 6, routes 2, view 3, main 0) + 26 integration |
| `cargo test -p social-web-view` | 23 passed |
| `cargo test --workspace` | green (0 failed) |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2818 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; loader/router contract) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `node tools/doc_lint.mjs` | ok (133 файла, 0 broken/cross-doc) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `node tools/p5_3/hydration_e2e.mjs --out artifacts/p5-3` | Chromium/Firefox/WebKit pass; cold low-end startup 1773 ms — известный environment-residual |
| `node tools/p6_1/login_smoke.mjs` | ok (2 auth attempts, 1 revoke; logout clears session, redirect `/login`, форма снова доступна) |

### Residual

- Shared Redis `SessionStore`, KMS-backed signing keys — auth-edge/multi-instance cutover; CAS-контракт уже готов к shared store.
- Logout UI (кнопка в header) — появится вместе с authenticated Tier 1 routes; сейчас `/logout` доступен как action.
- `requiresProfileCompletion` redirect — нужен `/profile` own (вернёт setup); флаг пока не сохраняется.
- Real data loading (`/api/auth/feed`) и остальные Tier 1 routes — следующие срезы; `session_guard` — их предусловие.
- **P6-1 не закрыт; коммитов нет.**
