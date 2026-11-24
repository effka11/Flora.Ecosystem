# P6-1 — Tier 1 auth slices — evidence

- **Дата:** 2026-11-23. **Пункт плана:** P6-1 (W7b2a1 non-chat Tier 1).
- **Статус:** **P6-1 закрыт в agent scope 2026-11-23** — все Tier 1 non-chat routes смонтированы, per-route technical evidence записан; production rollout (G2 declaration/P0-D9, real data contracts, shared Redis/KMS, dual-run) остаётся открытыми гейтами вне agent scope.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- **Вход:** HEAD `a14daf2` (`snake_case`, P6-0 закоммичен пользователем) для `/login`; `58d1292` (`p6-1`) для slice P6-1b; `624e5da` (`p6-1-2`) для P6-1c; `d78929e` (`p6-1c`) для P6-1d; `472d92f` (`p6-1g`) для P6-1h; `aeef625` (`p6-1h`) для P6-1i/P6-1j. Production cutover, `apps/web`/`apps/gov`, route table, nginx и FSCP не трогались.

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

## Slice P6-1c — `/people` + session-aware chrome (2026-11-23)

- **Вход:** HEAD `624e5da` (`p6-1-2`), дерево чистое. `/login`, `/logout`, `/feed`-фикстура, `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1c | Tier 1 `/people` + header logout UI | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; real data loading/охват остальных Tier 1 routes — residual) | гейты ниже | `social_web_view::content` (`Route::People`, `PeopleContent`, `PersonCard`, `AccountChrome`, `Active::People`, `ErrorKind::InvalidQuery`); `social_web_view::pilot::search_profiles`; `social_web_view::leptos_view` (`people_children`, header account area); `social_web_server::routes` (`/people`, `PageSession`, `PRIVATE_CACHE_CONTROL`/`COOKIE_VARY`); `flora-shell::render::render_response_with_body_and_cache`; i18n `people.*`/`nav.people`/`account.*`/`error.invalid_query*``

### Что сделано

| Часть | Изменение |
| --- | --- |
| `/people` | Committed Tier 1 route: SSR-список + GET-форма поиска (`q`, `InputType::Search`, hint, submit), фильтр по username/name/bio без учёта регистра, пустое состояние, счётчик результатов, «сбросить поиск», карточки со ссылкой на `/profile/{username}`; `aria-current="page"` на своей nav-записи. |
| Query contract | `q` обрезается, пустой = весь список; длина ≤64 символов, control characters запрещены (значение попадает в `data-flora-payload`). Повторный/недекодируемый `q` (`?q=a&q=b`) — локализованная 400-страница `InvalidQuery`, а не plain-text rejection axum. Подтверждено тестом. |
| SEO | `/people` — `index,follow`, canonical `{origin}/people`; любой `?q=` — `noindex,follow` и canonical на базовый список (search-варианты не индексируются и не плодят URL). |
| Session-aware chrome | Header рендерит либо logout-форму (`POST /logout`, hidden `__flora_csrf`, secondary-кнопка), либо ссылку «Войти» (`/login`); состояние — render-only `PageData.account`/`AccountChrome`, в hydration payload не входит (header не гидрируется). |
| CSRF на страницах | Для живой сессии existing `__Host-flora_csrf` переиспользуется, отсутствующий — mint + `Set-Cookie` на рендере страницы; токен в форме совпадает с cookie. |
| Кэш | Страница с живой сессией — `Cache-Control: private, no-store`; signed-out — `public, max-age=60`; обе — `Vary: Cookie, Accept-Language` (chrome зависит от cookie). Ошибки — `no-store`. |
| Rollback | `RouteFlags.people` + `SHELL_ROUTE_PEOPLE` (`0`/`off`): `/people` не монтируется, путь остаётся за front door; остальные routes не зависят. |
| i18n | `people.*` (13), `nav.people`, `account.sign_in`/`account.sign_out`, `error.invalid_query`/`_text` — en/ru/ar; `i18n_keys.rs` перегенерирован (70 ключей); parity-тест обновлён без ослабления. |
| Tooling | `ax_smoke`/`g1_evidence` — `/people` в матрице (4 routes × 3 locales × 3 engines), `peopleHeading` для no-JS; `hydration_e2e` — adopt `/people`, client-navigation через nav-ссылку `/people`, XSS-вектор `?q=<img …>`; `login_smoke` — signed-in header (logout-форма, нет sign-in), `private, no-store` на `/feed` и `/people`, logout кликом по кнопке формы, signed-out header. |

### Архитектурное решение

- **Данные `/people` — pilot-фикстура, не второй data path.** Профильный/поисковый wire-контракт (`/api/auth/users/*`, `/api/auth/profile/*`) не входит в `artifacts/contracts`; ручное зеркало DTO запрещено, добавление публичной схемы — отдельное решение владельца. Поэтому `/people` использует тот же детерминированный `pilot::PROFILES`, что и `/feed`/`/profile`, и остаётся non-production до контрактного среза. Real data loading — residual.
- **Chrome — server markup, не hydration.** Header не адоптируется клиентом (`hydrate_from(#flora-main, main_body)`), поэтому CSRF токен живёт только в отрендеренном DOM и в `PageData` (render-only), а `data-flora-payload` по-прежнему несёт closed route-данные. Переносить session state в payload не требуется и не планируется.
- **Per-user cache обязателен уже на chrome.** Даже публичная по контенту страница с logout-формой содержит session-bound CSRF, поэтому signed-in ответ — `private, no-store`, а signed-out — `Vary: Cookie`; общий кэш не может отдать чужой header.
- **Payload-bound поиск.** Поисковый текст — пользовательский ввод внутри hydration payload, поэтому ограничен по длине и очищен от control characters до рендера; иначе атрибут/подпись росли бы без границы.
- **Локализованные отказы вместо extractor-ошибок.** `Result<Query<_>, QueryRejection>` сохраняет единый error page, `Vary`/CSP заголовки и `no-store` для повторных/битых параметров.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-tokens -p social-web-view -p social-web-server` | ok (5+6 / 28 / 19 lib + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot) |
| `cargo test --workspace` | **2525 passed, 0 failed, 7 ignored** |
| `cargo check -p social-web-wasm-entry --target wasm32-unknown-unknown` | ok |
| `cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown` | ok |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2818 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; feature map exact) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `node tools/doc_lint.mjs` | ok (133 файла, 0 broken/cross-doc) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/p5_3/hydration_e2e.mjs` (release `272740ecbd40e819`, strict `14d18097d038e783`) | Chromium/Firefox/WebKit: adopt `/people`, navigation через `/people`, locales, no-JS, CSP/TT, mismatch fallback — pass; `webMobileLowEnd feedCold` 1886 ms — известный environment-residual |
| `node tools/a11y/ax_smoke.mjs` | AX structure 12/12 в Chromium/Firefox/WebKit (4 routes × 3 locales), unnamedLinks=0, CDP AX tree ok; WebKit Tab — известный G1-R3 |
| `node tools/a11y/g1_evidence.mjs` | axe 0 critical / 0 serious (12 прогонов на браузер), no-JS content/errors ok, TT enforced, styleAttrBlocked |
| `node tools/p6_1/login_smoke.mjs` | ok (2 auth attempts, 1 revoke; signed-in header, private cache, logout кликом) |

Браузер (Chromium, живой сервер): `/people` (ru/en/ar) — nav с `aria-current`, поле `ali`, «Найдено: 1», карточка Alice, «Сбросить поиск»; AR — `dir="rtl"`, nav справа, sign-in слева; signed-in — secondary-кнопка «Log out» справа, sign-in отсутствует. Единственная console-ошибка — `favicon.ico` 404 (asset pipeline — P4-1b).

### Residual

- Real data loading `/people`/`/profile`/`/feed` — нужны закрытые wire-контракты (владелец модуля) и `ClientCacheSnapshot` для authenticated data routes; `/people` пока на pilot-фикстуре.
- Остальные Tier 1 routes: `/feed/compose`, `/profile` own, `/settings`; `requiresProfileCompletion` redirect — вместе с `/profile` own. `/notifications` — закрыт в P6-1d ниже (данные — фикстура).
- Shared Redis `SessionStore` + KMS; per-route G1/G2 (INP/TBT/startup) и dual-run Next.js ↔ Rust на каждом route; production rollout после G2 + P0-D9.
- Bidi-мелочь: `@handle` и латинский bio внутри RTL-абзаца рендерятся по правилам Unicode bidi (как на `/profile/*`); отдельный `dir="ltr"`-контейнер — косметический срез.
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1d — `/notifications` + authenticated route gate (2026-11-23)

- **Вход:** HEAD `d78929e` (`p6-1c`), дерево чистое. `/login`, `/logout`, `/feed`, `/people`, `/profile/{username}`, `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1d | Tier 1 `/notifications` + authenticated route gate | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; real data/SSE/empty-error states и per-route G1/G2 — residual) | гейты ниже | `social_web_view::content` (`Route::Notifications`, `NotificationsContent`, `NotificationCard`, `Active::Notifications`, `nav.notifications`); `social_web_view::pilot` (`NotificationKind`, `Notification`, `NOTIFICATIONS`); `social_web_view::leptos_view` (`notifications_children`, signed-in-only nav entry); `social_web_server::routes` (`/notifications`, session gate, `redirect_to_login`); `SHELL_ROUTE_NOTIFICATIONS` rollback; i18n `nav.notifications`/`notifications.*``

### Что сделано

| Часть | Изменение |
| --- | --- |
| `/notifications` | Authenticated Tier 1 route: SSR-список из трёх пилотных уведомлений (лайк/подписка/упоминание), ссылка на публичный профиль автора; heading/intro/list label локализованы en/ru/ar. |
| Session gate | Живая shell-сессия обязательна: анонимный браузер получает `303 /login` с `Cache-Control: no-store` и `Vary: Cookie`; stale/отсутствующий session cookie тоже уходит на форму, не в 401-страницу (повторяет hard-redirect TS dashboard guard). Валидная сессия — `private, no-store`, `Vary: Cookie, Accept-Language`; CSRF для logout-формы минтится, если cookie нет. |
| SEO | Per-account страница — `noindex,nofollow`, без canonical/og:url (URL аккаунта не утекает в shared metadata). |
| Nav | `nav.notifications` рендерится только для живой сессии (signed-out публичные страницы не получают мёртвую ссылку); `aria-current="page"` ставит SSR, клиентский `sync_nav` повторяет маппинг после swap `<main>`. |
| Fixture boundary | `pilot::NOTIFICATIONS` — детерминированная non-production фикстура, ссылается только на `pilot::PROFILES`; это не второй data path (записано в module doc и residual). Обработчик **не** вызывает upstream, поэтому недоступный `flora-api` не может дать fail-open. |
| Rollback | `RouteFlags.notifications` + `SHELL_ROUTE_NOTIFICATIONS` (`0`/`off`): `/notifications` не монтируется, путь остаётся за front door; остальные routes не зависят. |
| i18n | `nav.notifications` + `notifications.{description,heading,intro,list,like,follow,mention,open}` — en/ru/ar; `i18n_keys.rs` перегенерирован (79 ключей); parity-тест обновлён без ослабления. |
| Tooling | `login_smoke` — анонимный redirect, signed-in list/private cache/`aria-current`/logout, screenshot; `hydration_e2e` — сценарий `notifications` (adoption + router round trip `/notifications` → `/people` → `/notifications`) во всех трёх движках; dev-сессия сеется в server env, cookie инжектится через `route.fetch`, потому что WebKit отклоняет Secure `__Host-` cookie на http test-origin. |

### Архитектурное решение

- **Gate по live session, не по access-token.** `/notifications` не грузит upstream-данные: страница читает фикстуру, поэтому ей достаточно существования session record; refresh-путь (`session_guard`) остаётся обязательным для будущих data routes, а не для статического shell-рендера. Недоступный `flora-api` не влияет на страницу и не даёт 503.
- **Аноним — redirect, а не страница.** Hard `303 /login` совпадает с TS behaviour и не рендерит приватный shell; `no-store` + `Vary: Cookie` не позволяют кэшу зафиксировать решение.
- **Приватность на уровне заголовков и метаданных.** `private, no-store` защищает logout-CSRF/список от shared cache; `noindex,nofollow` и отсутствие canonical не публикуют per-account URL.
- **Условная навигация без дрейфа.** Signed-in-only entry — server markup; `NAV_HREFS` включает `/notifications`, `Active::Notifications::nav_href` даёт SSR `aria-current`, а `sync_nav` пропускает отсутствующую ссылку у signed-out браузера. Никакого session state в hydration payload не появилось.
- **Фикстура как явно записанный non-production срез.** Контракта уведомлений в `artifacts/contracts` нет; ручное зеркало DTO запрещено, поэтому данные остаются детерминированной фикстурой до контрактного среза (тот же приём, что `/people`), а не вторым источником данных.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-tokens -p social-web-view -p social-web-server` | ok (5 + parity 6 / 31 / 23 lib + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot) |
| `cargo test --workspace --quiet` | **2532 passed, 0 failed, 7 ignored** |
| `node tools/wasm_assets.mjs` (release / release-ui / strict) | ok; release `1d111c050adb435f` 970 461 B / 225 233 B gzip, UI `584081941612d485` 970 479 B, strict `bc8c928adb14398a` 4 473 250 B / 611 657 B; +28 312 B raw / +4 360 B gzip к P6-1c |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2818 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; feature map exact) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `node tools/doc_lint.mjs` | ok (133 файла, 0 broken/cross-doc) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `node tools/p6_1/login_smoke.mjs` | ok (2 auth attempts, 1 revoke; anonymous `/notifications` → `/login`; signed-in list 3, private cache, `aria-current`, logout) |
| `node tools/p5_3/hydration_e2e.mjs --out artifacts/p6-1d` | Chromium/Firefox/WebKit: все сценарии pass, включая `notifications` (adopt, router round trip, RTL); cold low-end 1 912 ms — известный environment-residual, warm 299 ms на последнем прогоне (диапазон 274–318 ms, тонкая маржа) |

Браузер (Chromium, живой сервер): анонимный `/notifications` → `/login` с формой; после входа — три строки уведомлений, ссылки на `/profile/*`, current nav entry, logout-форма, `private, no-store`; скриншот `artifacts/p6-1/notifications-signed-in.png`. Hydration adoption, router round trip и RTL — Chromium/Firefox/WebKit.

### Residual

- Real notification data + SSE lifetime/reconnect — нужен закрытый wire-контракт владельца модуля и `ClientCacheSnapshot`; страница пока на детерминированной фикстуре (non-production).
- Empty/error states уведомлений появятся вместе с data contract (сейчас фикстура непустая; dead empty-branch не вводился).
- `/notifications` не входит в анонимную G1/ax-матрицу (route требует сессии); signed-in G1/ax-прогон — отдельный harness-срез. Per-route G1/G2 и dual-run Next.js ↔ Rust остаются residual P6-1.
- Shared Redis `SessionStore` + KMS; `requiresProfileCompletion` redirect ждёт `/profile` own; остальные Tier 1 routes (`/feed/compose`, `/profile` own, `/settings`) — следующие срезы.
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1e — `/profile` own + `requiresProfileCompletion` (2026-11-23)

- **Вход:** HEAD `3452683` (`p6-1-3`), дерево чистое. `/login`, `/logout`, `/feed`, `/people`, `/profile/{username}`, `/notifications`, `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1e | Tier 1 `/profile` own + profile-completion redirect | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; viewer/profile contract, settings и compose — residual) | гейты ниже | `social_web_view::content` (`Route::ProfileOwn`, `ProfileOwnContent`, `Active::ProfileOwn`, `Chrome.profile_label`, `NAV_HREFS` 5, `PROFILE_HREF`); `social_web_view::pilot` (`VIEWER`/`viewer()`); `social_web_view::leptos_view` (`profile_own_children`, `profile_posts_list`, signed-in-only nav entry); `social_web_server::routes` (`/profile`, session gate, `SHELL_ROUTE_PROFILE`); `social_web_server::login` (`PROFILE_COMPLETION_LOCATION`, digest-selected redirect)`

### Что сделано

| Часть | Изменение |
| --- | --- |
| `/profile` | Authenticated Tier 1 route: H1/viewer name, handle, bio, три собственных поста из пилотной фикстуры, ссылка на публичный профиль и на `/people`, back-to-feed. |
| Session gate | Анонимный и stale-браузер получает `303 /login` с `no-store` и `Vary: Cookie`; живая сессия — `private, no-store`, `Vary: Cookie, Accept-Language`, CSRF для logout-формы минтится при отсутствии cookie. |
| SEO | Per-account страница — `noindex,nofollow`, без canonical/og:url. |
| Nav | `nav.profile` рендерится только для живой сессии; `Active::ProfileOwn` даёт SSR `aria-current="page"`, клиентский `sync_nav` повторяет маппинг после swap `<main>`. Публичный `/profile/{username}` (`Active::Profile`) по-прежнему не маркирует nav. |
| Profile completion | `LoginResponse.requiresProfileCompletion=true` теперь ведёт на `/profile`, а не на `/feed`; digest идемпотентности (`login:redirect:/profile`) выбирает тот же landing при replay, поэтому повторная отправка не меняет цель. |
| Rollback | `RouteFlags.profile` + `SHELL_ROUTE_PROFILE` (`0`/`off`): `/profile` не монтируется, публичный `/profile/{username}` и остальные routes не зависят. |
| i18n | `nav.profile`, `profile.own_{title,description,posts,public}` — en/ru/ar; `i18n_keys.rs` перегенерирован (84 keys); parity-тест обновлён без ослабления. |
| Tooling | `login_smoke` — анонимный `/profile` redirect, signed-in viewer/posts/current nav, отдельный вход с `requiresProfileCompletion=true` → `/profile`; `hydration_e2e` — сценарий `profileOwn` (adoption + router round trip `/profile` → `/people` → `/profile`) во всех трёх движках. |

### Архитектурное решение

- **Landing выбирает upstream, а не shell.** `requiresProfileCompletion` приходит в закрытом `LoginResponse`; shell не выводит его из локального состояния. Idempotency-запись хранит digest с выбранной целью, поэтому 303-replay воспроизводит исходное решение, а не дефолт.
- **Viewer identity — записанная фикстура.** Контракта `/api/auth/me` в `artifacts/contracts` нет; ручное зеркало DTO запрещено. Страница рендерит `pilot::VIEWER` (alice), как `/notifications` рендерит пилотные уведомления; это non-production slice, не второй data path.
- **Приватность на уровне заголовков и метаданных.** `private, no-store` защищает logout-CSRF/посты от shared cache; `noindex,nofollow` и отсутствие canonical не публикуют per-account URL.
- **Один список постов на два экрана.** `profile_posts_list` — общий рендер для публичного и собственного профиля, поэтому разметка/identity списка не расходятся; различается только ключ списка (`profile` / `profile-own`).
- **Условная навигация без второго вида.** Оба authenticated entries (profile, notifications) — server markup; hydration payload не получил session state, а `sync_nav` пропускает отсутствующие ссылки у signed-out браузера.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-tokens -p social-web-view -p social-web-server` | ok (5 + parity 6 / 34 with `leptos-ssr` / 26 lib + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot) |
| `cargo test --workspace --quiet` | **2538 passed, 0 failed, 7 ignored** (baseline P6-1d 2532; +6) |
| `node tools/wasm_assets.mjs` (release / release-ui / strict) | ok; release `c718ec7ccd381845` 1 002 060 B / 230 399 B gzip, UI `214ef2655f2fa802` 1 002 078 B / 230 401 B, strict `916e1356f9d7b8b8` 4 605 155 B / 624 374 B; route group ≤2.0 MB и UI ≤0.7 MB compressed — в бюджете |
| `cargo check -p social-web-wasm-entry --features hydrate,core --target wasm32-unknown-unknown` | ok |
| `cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown` | ok |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2818 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; feature map exact) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `node tools/doc_lint.mjs` | ok (133 файла, 0 broken/cross-doc) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok (lint: 30 warnings, 0 errors) |
| `npm test` | mobile 3 test files fail (RN `import typeof` Flow entry, environment residual P6-0); остальные workspaces green, 1083/1084 mobile tests pass |
| `node tools/p6_1/login_smoke.mjs` | ok (3 auth attempts, 1 revoke; anonymous `/profile` → `/login`; signed-in own profile; completion login → `/profile`) |
| `node tools/p5_3/hydration_e2e.mjs --out artifacts/p6-1e` | Chromium/Firefox/WebKit: все сценарии pass, включая `profileOwn` (adopt, router round trip, RTL); cold low-end 1 941 ms и warm 296 ms — известный environment-residual (диапазон 274–318 ms) |
| `node tools/a11y/ax_smoke.mjs` | Chromium/Firefox/WebKit: AX structure 12/12, unnamedLinks=0; skip-link Enter → `#flora-main`; content link Enter → `/profile/alice` |

Браузер (Chromium, живой сервер): анонимный `/profile` → `/login`; после входа — viewer «Alice», три поста, ссылка на публичный профиль, current nav entry, logout-форма, `private, no-store`; вход с `requiresProfileCompletion=true` завершается на `/profile`. Скриншоты — `artifacts/p6-1/profile-signed-in.png`, `profile-completion.png`.

### Residual

- Viewer/profile contract (`GET /api/auth/me`, `/api/auth/me/security`) отсутствует в `artifacts/contracts`; страница на пилотной фикстуре, форма завершения профиля не реализована.
- `/settings` и `/feed/compose` — оставшиеся Tier 1 routes; real data loading (`/api/auth/feed`, `/profile`, `/people`), `ClientCacheSnapshot` для authenticated data routes и shared Redis `SessionStore`/KMS остаются residual P6-1.
- Signed-in G1/ax-прогон и per-route G1/G2, dual-run Next.js ↔ Rust — отдельные harness/гейт-срезы.
- `requiresProfileCompletion` применяется только на login; refresh/rotation флаг не переоценивает (redirect-решение принимается один раз при входе).
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1f — `/settings` 2FA forms (2026-11-23)

- **Вход:** HEAD `3452683` (`p6-1-3`); срез P6-1e находился в рабочем дереве (не закоммичен) и не перезаписывался. `/login`, `/logout`, `/feed`, `/people`, `/profile`, `/notifications`, `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1f | Tier 1 /settings (2FA) | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; 2FA status contract и остальные settings tabs — residual) | гейты ниже | flora-shell AuthUpstream setup/enable/disable + SetupOutcome/AccountOutcome; social_web_server::settings (SSR-only forms, session-bound tokens, access-token hop); Route::Settings/SettingsRender/SettingsContent; profile→settings link; SHELL_ROUTE_SETTINGS`

### Что сделано

| Часть | Изменение |
| --- | --- |
| `/settings` | Authenticated Tier 1 page: security section, setup form (password), disable form (password + code), post-redirect notices (`?status=enabled|disabled`), error alerts, back-to-profile. |
| Upstream | `AuthUpstream` получил `begin_two_factor_setup`/`enable_two_factor`/`disable_two_factor` поверх закрытых DTO (`TwoFactorPasswordRequest`, `TwoFactorCodeRequest`, `DisableTwoFactorRequest`, `TwoFactorSetupResponse`); `ReqwestAuthUpstream` ходит на `/api/auth/me/2fa/setup`, `/enable`, `DELETE /api/auth/me/2fa` с Bearer из server-side session. Default methods — fail-closed `Unavailable`. |
| Disclosure | Setup secret и otpauth URI живут только в render-состоянии: не входят в hydration payload, не кэшируются (`private, no-store`), не логируются, `Debug` рендер-структур редактирует секрет и single-use токены. Страница SSR-only (как `/login`). |
| Enrolment replay | Idempotency-запись хранит только status/digest, не тело: повтор того же setup-токена отдаёт 200 с «формой истекла» и не повторяет секрет; upstream повторно не вызывается. |
| Session | Формы привязаны к сессии (`FormTokenBinding.session_id`), проверяются origin/CSRF/honeypot/min-fill/rate-limit/idempotency. `401` от upstream удаляет shell-сессию и уводит на `/login`; недоступность сохраняет сессию и даёт 503. |
| Artifact | `/settings` никогда не гидрируется, поэтому его view и resolver собраны только под `leptos-ssr`; hydrate-артефакт route group не содержит settings-кода (иначе +89 KB raw / +14 KB gzip). |
| Rollback | `RouteFlags.settings` + `SHELL_ROUTE_SETTINGS` (`0`/`off`): `/settings` не монтируется, остальные routes не зависят. |
| Навигация | Settings не добавлен в primary nav (не изобретается продуктовый nav): ссылка «Settings» рендерится на собственном профиле. |
| i18n | 27 ключей (`settings.*`, `profile.own_settings`) — en/ru/ar; `i18n_keys.rs` перегенерирован (111 keys); parity-тест обновлён без ослабления. |
| Tooling | `login_smoke` — anonymous `/settings` redirect, signed-in page/SSR-only, setup → secret → enable → notice → disable → notice против stub `flora-api` (2FA 1/1/1); `hydration_e2e` — `profileOwn.settingsNativeNavigation`: router уходит в native navigation на SSR-only страницу, payload/script/hydration markers отсутствуют. |

### Архитектурное решение

- **Закрытые DTO — единственный вход.** Все три мутации используют generated `flora-client-api-contracts`; ручное зеркало отсутствует. Upstream-ответ setup валидируется (ASCII secret ≤256, `otpauth://` URI ≤2048 без control characters); нарушение контракта — `Unavailable`, а не рендер.
- **Секрет не хранится.** Setup-ответ показывает секрет один раз в том же 200-ответе; idempotency record не содержит тела, поэтому replay не может вернуть секрет. Это исключает второй store и утечку через кэш/ответ.
- **Нет status-контракта — нет ложного состояния.** `GET /api/auth/me/security` не описан в `artifacts/contracts`; страница не утверждает, включён ли 2FA, а показывает результат конкретного действия и post-redirect notice.
- **SSR-only без дрейфа.** Hydrated-маршруты по-прежнему имеют один Leptos view для SSR и hydration. `/settings` — форма с single-use токенами и секретом, поэтому hydration не допускается; его view/resolver исключены из wasm через `cfg(feature = "leptos-ssr")`, а не продублированы.
- **Один auth edge.** Cookie несёт opaque session id; access token и refresh не покидают shell. `401`/rejected refresh — выход; недоступность upstream — fail closed с сохранением сессии.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-shell` | 203 passed (+4 transport/classify/redaction) |
| `cargo test -p social-web-view --features leptos-ssr` | 38 passed (+4) |
| `cargo test -p social-web-server` | 37 lib (+11) + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot |
| `cargo test --workspace --quiet` | **2557 passed, 0 failed, 7 ignored** (baseline P6-1e 2538; +19) |
| `node tools/wasm_assets.mjs` (release / release-ui / strict) | ok; release `1a4f5f2fee56c12c` 1 021 140 B / 231 687 B gzip, UI `809c977f242ef05d` 1 021 158 B / 231 684 B, strict `c8c8cf8773621764` 4 661 219 B / 625 268 B; route group ≤2.0 MB и UI ≤0.7 MB compressed — в бюджете; +1.3 KB gzip к P6-1e после исключения settings из hydrate-артефакта |
| `cargo check -p social-web-wasm-entry --features hydrate,core --target wasm32-unknown-unknown` | ok |
| `cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown` | ok |
| `cargo run -p flora-contracts-schema -- generate --check` | ok, 15 артефактов |
| `node tools/check_path_names.mjs` | ok, 2819 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; feature map exact) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `node tools/doc_lint.mjs` | ok (133 файла, 0 broken/cross-doc) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok (lint: 30 warnings, 0 errors; mobile RN-entry test residual — P6-0 environment) |
| `node tools/p6_1/login_smoke.mjs` | ok (3 auth attempts, 1 revoke, 2FA setup/enable/disable 1/1/1; anonymous `/settings` → `/login`; setup → secret → enable → notice → disable → notice) |
| `node tools/p5_3/hydration_e2e.mjs --out artifacts/p6-1f-final` | Chromium/Firefox/WebKit: все сценарии pass, включая `profileOwn.settingsNativeNavigation` (payload=false, scripts=0, forms=2, hydrated=false); low-end cold 1 952 ms и warm 300 ms (Chromium-only) / 314–316 ms (полный прогон) — известный environment-residual (диапазон 274–318, тонкая маржа); webCi startup 26 ms |
| `node tools/a11y/ax_smoke.mjs` | Chromium/Firefox/WebKit: AX structure 12/12, unnamedLinks=0 |

Браузер (Chromium, живой сервер): signed-in `/settings` — две формы, `private, no-store`, ноль `<script>`, нет `data-flora-payload`; setup показывает ключ `JBSWY3DPEHPK3PXP` и otpauth URI, появляется третья форма; enable → `/settings?status=enabled` с notice; disable → `/settings?status=disabled` с notice. Скриншоты — `artifacts/p6-1/settings-signed-in.png`, `settings-enrolment.png`.

### Residual

- Нет закрытого 2FA status contract (`GET /api/auth/me/security`): страница не показывает текущее состояние и не блокирует повторный setup на клиенте; конфликт возвращается upstream.
- Остальные settings tabs (account/privacy/feed/customization/notifications) — вне среза; их контракты не закрыты.
- Shared Redis `SessionStore` + KMS, signed-in G1/ax, per-route G1/G2, dual-run Next.js ↔ Rust — остаются residual P6-1.
- Low-end warm startup ходит по границе 300 ms (274–318) — environment-residual; production-замер и бюджетный gate — на rollout-срезе.
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1g — root entry + full Tier 1 rollback matrix (2026-11-23)

- **Вход:** HEAD `7bacce6` (`p6-1f`), дерево чистое. `/login`, `/logout`, `/feed`, `/people`, `/profile`, `/profile/{username}`, `/notifications`, `/settings` и `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1g | Tier 1 `/` entry + full rollback matrix | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; per-route G1/G2, real data и dual-run ops — residual) | гейты ниже | routes::root (303 `/login`); RouteFlags.root/feed/profile_public/rules; SHELL_ROUTE_ROOT/_FEED/_PROFILE_PUBLIC/_RULES; login_smoke root path`

### Что сделано

| Часть | Изменение |
| --- | --- |
| `/` | Entry redirect: `303` на `/login`, `Cache-Control: no-store`, `Vary: Cookie`. Shell не рендерит root; signed-in браузер доводится до `/feed` самой формой. |
| Rollback | `RouteFlags` получил `root`, `feed`, `profile_public`, `rules`; env — `SHELL_ROUTE_ROOT`, `SHELL_ROUTE_FEED`, `SHELL_ROUTE_PROFILE_PUBLIC`, `SHELL_ROUTE_RULES`. Каждый route монтируется независимо; `/logout` остаётся смонтированным всегда. |
| `app_with` | Пилотные routes (`/feed`, `/profile/{username}`, `/rules`) больше не монтируются безусловно; `Router::new()` содержит только `/logout`, остальное — за флагами. |
| Tests | +5: root redirect (anonymous и stale cookie), root/feed/public-profile/rules rollback unmount только своего маршрута; `RouteFlags::all()` проверяет все девять полей. |
| Tooling | `login_smoke` проверяет root: anonymous `/` → `/login` с формой; signed-in `/` → `/feed`. |

### Архитектурное решение

- **Root — redirect, а не страница.** Shell не владеет landing-решением: `/` всегда ведёт на форму, форма уже решает signed-in (`/feed`) и `requiresProfileCompletion` (`/profile`). Так root не дублирует session/landing-логику и не становится вторым входом.
- **Один флаг на маршрут.** Dual-run откат работает без redeploy route table: выключенный путь не монтируется, и его обслуживает front door. `/logout` — действие, а не страница: он не флагуется, чтобы stale-сессию можно было снять при любом rollout-состоянии.
- **Пилотные route-флаги не меняют поведение по умолчанию.** `from_env` включает всё, кроме явного `0`/`off`/`false`/`disabled`; smoke/E2E без env остаются на полном наборе.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p social-web-server` | 42 lib (+5) + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot |
| `cargo test --workspace --quiet` | green (0 failed; +5 к P6-1f) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/doc_lint.mjs` | 133 файла, 0 broken/cross-doc |
| `node tools/p6_1/login_smoke.mjs` | ok (root: anonymous → `/login`, signed-in → `/feed`; 3 auth attempts, 1 revoke, 2FA 1/1/1) |

### Residual

- Per-route G1/G2 evidence для `/people`, `/notifications`, `/profile`, `/settings`; real data loading (`/api/auth/feed`, `/profile`, `/people`) и `/feed/compose` — нужны закрытые контракты владельцев модулей; 2FA status contract; shared Redis `SessionStore` + KMS; dual-run Next.js ↔ Rust (front door уже поддержан, evidence — ops-срез).
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1h — per-route Tier 1 a11y gate (2026-11-23)

- **Вход:** HEAD `472d92f` (`p6-1g`), дерево чистое. `/login`/`/logout`, `/feed`, `/people`, `/profile`, `/profile/{username}`, `/notifications`, `/settings`, `session_guard` и rollback-флаги не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1h | Tier 1 per-route a11y gate | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; G2-метрики/IME/SEO auth-страниц, real data и dual-run — residual) | гейты ниже | tools/a11y/ax_smoke.mjs: --spawn-shell/--session/--axe, +`/login`, +`/profile`/`/notifications`/`/settings`; LoginContent.form_label (localized aria-label)`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Harness | `ax_smoke` получил opt-in `--spawn-shell` (сам поднимает shell и dev-сессию), `--session` (`/profile`, `/notifications`, `/settings` с cookie), `--axe` (WCAG 2.0/2.1 A+AA на каждом route/locale/engine) и `--session-cookie` для внешнего shell. Гейт проверяет `status=200`, фактический path и структуру каждого маршрута. |
| Routes | Публичный набор дополнен `/login`; аутентифицированный — тремя Tier 1 страницами, включая две SSR-only (`/login`, `/settings`). 3 locale × 8 routes = 24 комбинации на браузер. |
| Login label | Accessible name формы был захардкожен `"Login"`; теперь `LoginContent.form_label` = локализованный H1 (`Log in` / `Вход` / `تسجيل الدخول`) и рендерится в `aria-label`; тесты проверяют все три locale. |
| WebKit | `Secure` cookie не отправляется engine-ом по http; harness ставит тестовую cookie `secure=false` только для WebKit (shell читает тот же header, production-cookie остаётся `Secure`), поэтому auth-страницы покрыты всеми тремя движками. |

### Архитектурное решение

- **Один substrate — один гейт.** `ax_smoke` продолжает проверять тот же SSR/Leptos вывод; auth-страницы не требуют upstream на GET (`/notifications`/`/profile` — фикстуры, `/settings` status не запрашивает), поэтому гейт детерминирован и не зависит от сети.
- **Axe без ослабления CSP.** Код axe вводится через `page.evaluate`, а не inline `<script>`; гейт — только critical/serious, moderate/minor записываются для следующих срезов.
- **WebKit — честный engine-результат, не подмена.** Cookie-fallback меняет только тестовый атрибут `Secure`; страница, shell и session lookup — те же. Tab-to-links в WebKit остаётся известным `G1-R3`; skip-link focus+Enter доказывает app-side во всех движках.

### Проверки

| Команда | Результат |
| --- | --- |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe --out artifacts/p6-1/per-route` | Chromium/Firefox/WebKit: AX structure **24/24**, unnamedLinks=0; axe 0 violation(s), critical/serious=0; Chromium CDP AX tree ok; keyboard skipFocus/skipEnter ok во всех трёх движках (WebKit `tab=BODY` — известный `G1-R3`) |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p social-web-view --features leptos-ssr` | 38 passed |
| `cargo test --workspace --quiet` | green (0 failed) |
| `node tools/p6_1/login_smoke.mjs` | ok (3 auth attempts, 1 revoke, 2FA 1/1/1) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/doc_lint.mjs` | 133 файла, 0 broken/cross-doc |
| `node tools/check_path_names.mjs` | 2819 paths, baseline 0 |

### Residual

- Per-route G2-метрики (INP/TBT/startup), IME/text-editing и signed-in keyboard matrix — следующие срезы; auth-страницы — `noindex`, SEO-матрица к ним не применяется.
- Real data loading (`/api/auth/feed`, `/profile`, `/people`) и `/feed/compose` — нужны закрытые контракты владельцев модулей; 2FA status contract; shared Redis `SessionStore` + KMS; dual-run Next.js ↔ Rust.
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1i — G2 pre-flight per Tier 1 route (2026-11-23)

- **Вход:** HEAD `aeef625` (`p6-1h`), дерево чистое. `/login`, `/logout`, `/feed`, `/people`, `/profile`, `/profile/{username}`, `/notifications`, `/settings`, `session_guard` и rollback-флаги не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1i | G2 pre-flight per Tier 1 route | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; G2 declaration, IME, cache/navigation и product value — residual) | гейты ниже | hydration_e2e `--g2-smoke`: G2_ROUTES (8 routes, auth cookie injection), reflow/reduced-motion/axe per route`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Route set | G2 pre-flight расширен с трёх публичных маршрутов до всех Tier 1: `/feed`, `/profile/alice`, `/people`, `/rules`, `/login`, `/profile`, `/notifications`, `/settings`. Auth-страницы получают dev-сессию инъекцией `Cookie` на document-навигации (тот же механизм, что в adoption-сценариях). |
| Reflow | 640/320 CSS px на каждом маршруте (16 замеров на engine); `horizontalOverflow=false` на всех в Chromium/Firefox/WebKit. |
| Reduced motion | `prefers-reduced-motion: reduce` на каждом маршруте: `animated=0`, `transitioned=0` во всех трёх движках. |
| Axe | axe-core (WCAG 2.0/2.1 A+AA) на каждом маршруте, включая SSR-only `/login`/`/settings`: **0 critical / 0 serious** × 8 routes × 3 engine. |
| Report | Сводка печатает число routes и перечень переполненных; `notApplicable` обновлён: IME/editing теперь применимы (есть формы), но не измеряются в evidence-only прогоне. |

### Архитектурное решение

- **Та же сессия, что у adoption-тестов.** Отдельный auth-механизм не вводится: document-запрос несёт `__Host-flora_refresh` dev-сессии, сервер решает сессию как в обычном запросе; Secure-cookie policy браузера не влияет на результат.
- **SSR-only страницы не ждут hydration.** У `/login` и `/settings` нет hydration payload; `g2RoutePage` ждёт гидрацию только для маршрутов с payload, поэтому axe/reflow проверяют фактический DOM, а не timeout.
- **Evidence-only остаётся evidence-only.** `evidenceOnly=true, signOff=false, budgetGate=false`; G2 не объявляется, product-value и cache/navigation budget остаются отдельными гейтами.

### Проверки

| Команда | Результат |
| --- | --- |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke --out artifacts/p6-1/g2-smoke` | все adoption/No-JS/TT/navigation/mismatch сценарии — pass во всех трёх движках; рефлоу 8 routes × 640/320 — overflow=false; reduced-motion 0/0; axe 0/0 на всех 8 маршрутах в Chromium/Firefox/WebKit; hydration-XSS — flagged=none |
| Low-end startup | chromium cold 1 950 ms / warm 302 ms — известный environment-residual P5-3 (transfer-bound, вне бюджета 300 ms); web-ci 69 ms / 23 ms — pass |
| `node --check tools/p5_3/hydration_e2e.mjs` | ok |
| `cargo test --workspace --quiet` | green (0 failed) |
| `node tools/doc_lint.mjs` | 133 файла, 0 broken/cross-doc |

### Residual

- G2 declaration, goal/product-value study, cache/navigation budget и IME/text-editing — отдельные гейты/человеческие срезы; WebKit `focus.skipLink=false` — известный `G1-R3` (Tab policy), app-side подтверждён `ax_smoke`.
- Real data loading, `/feed/compose`, 2FA status, shared Redis `SessionStore` + KMS, dual-run Next.js ↔ Rust — без изменений.
- **P6-1 не закрыт; коммитов нет.**

## Slice P6-1j — `/feed/compose` + P6-1 closure (2026-11-23)

- **Вход:** HEAD `aeef625` (`p6-1h`); срез P6-1i находился в рабочем дереве и не перезаписывался. `/login`, `/logout`, `/feed`, `/people`, `/profile`, `/profile/{username}`, `/notifications`, `/settings`, `session_guard` не переписывались; production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP не менялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-1j | Tier 1 /feed/compose + P6-1 closure | opencode/go/deepseek-v4.1-flash (in-thread) | done | гейты ниже | feed contract v2 (`CreatePostRequest`/`CreatePostResponse`); flora-shell `content_upstream`; `compose.rs` SSR-only form; `SHELL_ROUTE_COMPOSE`; i18n; login_smoke/ax_smoke/G2 route matrix`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Контракт | `artifacts/contracts/feed` → `x-feed-version: 2`: добавлены `CreatePostRequest` (closed, без required, nullable `content` ≤5000 / `communityId`) и `CreatePostResponse` (`postUuid`/`content`/`createdAt`); 7 fixtures; generated Rust/TS копии перегенерированы; README обновлён. Wire `POST /api/auth/posts` не менялся — это экспорт существующего endpoint. |
| Shell port | `flora-shell::content_upstream`: `ContentUpstream`/`ReqwestContentUpstream`, `/api/auth/posts`, Bearer из server-side session, timeout 5 s/body cap 64 KB, `200/201` parsed через generated DTO, `400/403/409/422` → `Rejected { status }`, `401` → `Unauthenticated`, остальное — `Unavailable`; `Debug` не печатает текст. `ShellState.content` + `with_content`; thin binary подключает port в `run.rs`. |
| `/feed/compose` | Authenticated SSR-only GET/POST форма: same-origin → rate limit → form token → request/timing → idempotency → upstream → store result; session-bound single-use token, CSRF/honeypot/min-fill; пустой/длинный текст отклоняется до upstream с сохранением черновика; `403` → Forbidden, `400/422` → Rejected; `401` удаляет shell-сессию и уводит на `/login`; успех — `303 /feed`; `SHELL_ROUTE_COMPOSE` rollback. |
| View/i18n | `Route::Compose`, `ComposeContent`/`ComposeRender`/`ComposeErrorKind`, SSR-only view с textarea (label/hint/error/aria), signed-in ссылка «Compose» на `/feed`; 17 ключей en/ru/ar (127 всего); `flora-ui-textarea` в component CSS. |
| Tooling | `login_smoke` — stub `POST /api/auth/posts` + compose flow (форма → ввод → redirect `/feed`, 1 upstream call); `ax_smoke` и G2 matrix включают `/feed/compose` (9 routes). |

### Закрытие P6-1

**P6-1 закрыт в agent scope 2026-11-23.** Все committed Tier 1 non-chat маршруты (`/`, `/login`, `/feed`, `/feed/compose`, `/profile`, `/profile/{username}`, `/settings`, `/people`, `/notifications`, `/rules`) смонтированы в одном route group, имеют per-route rollback-флаг и per-route technical evidence (AX/axe/reflow/reduced-motion/hydration; G1 public — закрыт ранее). Production rollout **не объявлен**: G2 declaration и P0-D9 остаются человеческими гейтами (architecture-first decision 2026-11-22), production cutover запрещён до них.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo run -p flora-contracts-schema -- generate --check` | 15 артефактов совпадают |
| `cargo run -p flora-contracts-schema -- check` | 8 схем well-formed; feed green accepted, red rejected |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p social-web-server` | 49 lib (+7) + 6 assets + 1 check + 7 hydration + 16 pages + 4 snapshot |
| `cargo test --workspace --quiet` | green (0 failed) |
| `node tools/wasm_assets.mjs` (release / release-ui / strict) | release `bd3cda5ec6032c76` 1 043 375 B / 237 806 B gzip; UI `b11c0f33b1fcf5cf` 1 043 393 B / 237 812 B; strict `fd88dc8cbe113ae1` 4 713 125 B / 640 751 B; route group ≤2.0 MB и UI ≤0.7 MB compressed — в бюджете |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | Chromium/Firefox/WebKit: AX structure **27/27** (9 routes × 3 locale), unnamedLinks=0, axe 0 critical/serious; Chromium CDP AX tree ok |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 16 сценариев × 3 engine — pass; рефлоу 9 routes × 640/320 — overflow=false; reduced-motion 0/0; axe 0/0 на 9 routes × 3 engine; hydration-XSS none; low-end cold/warm — известный environment-residual P5-3; WebKit focus — `G1-R3` |
| `node tools/p6_1/login_smoke.mjs` | ok (3 auth, 1 revoke, 2FA 1/1/1, posts 1; anonymous compose → `/login`, signed-in compose → `/feed`) |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/doc_lint.mjs` | 133 файла, 0 broken/cross-doc |
| `node tools/check_path_names.mjs` | 2 828 paths, baseline 0 |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm profiles, feature map exact |
| `pwsh ./tools/validate_architecture_rust.ps1` / `python tools/architecture_docs.py --check` | 75 crates / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok (0 errors; 30 mobile warnings) |
| `npm run test` | 1 083/1 084 tests; 3 mobile RN-entry files / 1 test — известный P6-0 environment-residual (Flow entry после чистого `npm ci`), не связан с P6-1 |

### Остаточные гейты P6-1 (не блокируют agent closure)

- G2 declaration/product-value study/cache-navigation budget и P0-D9 — human/product gates; production cutover не объявлен.
- Real data loading `/api/auth/feed`, `/profile`, `/people` — нужны закрытые контракты владельцев модулей; 2FA status contract; `/settings` остальные tabs.
- Shared Redis `SessionStore` + KMS (multi-instance), dual-run Next.js ↔ Rust production evidence.
- WebKit Tab-to-links (`G1-R3`) и low-end startup (environment) — записанные residuals.
- **Коммитов нет.**
