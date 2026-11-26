# P6-2 — production chat (W7b2a2) — evidence

## Slice P6-2a — origin-bridge token seam (2026-11-24)

- **Вход:** HEAD `2d23886` (`p6-1`, P6-1 закрыт в agent scope), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; chat route group, messaging origin provisioning и `/messages` не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2a | origin bridge: ticket → token → epoch-check (agent slice) | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; chat route group, messaging proxy, postMessage handshake, bootstrap/canary — residual) | гейты ниже | auth schema v2 `MeResponse`; shell schema v2 `BridgeExchangeRequest`/`BridgeTicketGrant`/`BridgeToken`; `AuthUpstream::me`; `bridge_gate`; `bridge_token`; `ReplayKeyRole::BridgeToken`; `SHELL_MESSAGING_ORIGIN`/`SHELL_BRIDGE_RATE_LIMIT`; epoch-check `aud=messaging` + CORS`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Auth contract | `artifacts/contracts/auth` → `x-auth-version: 2`: добавлен `MeResponse` — экспорт уже существующего `GET /api/auth/me` (`flora-users`), wire не менялся. Обязательные поля непустые: `userUuid`, `username`, `displayName`, `status`, `phone`, `email`, `followersCount`, `followingCount`, `accountBlocked`; nullable: `gender`, `birthDate`, `avatarUuid`, `accountBlockedUntil`. 3 фикстуры; Rust/TS копии перегенерированы. |
| Shell contract | `artifacts/contracts/shell` → `x-shell-version: 2`: `BridgeExchangeRequest` (`ticket` в POST body, не в URL), `BridgeTicketGrant` (`ticket`/`origin`/`exp`, без `session_id`/`user_id`) и `BridgeToken` (`aud` const `messaging`, 256-bit `token`, `exp`). 4 green + 3 red фикстуры; generated Rust перегенерирован. |
| Viewer port | `flora-shell::auth_upstream`: `AUTH_ME_PATH`, `ViewerOutcome { Viewer(Box<MeResponse>), Unauthenticated, Unavailable }` (Debug редактирует профиль), `AuthUpstream::me` (default fail-closed `Unavailable`, как у 2FA-портов), `ReqwestAuthUpstream::me` (GET, Bearer, timeout/body cap, closed-contract parse; `401/403` → `Unauthenticated`). |
| Ticket issue | `POST /api/bridge/ticket`: same-origin (`Origin`/`Sec-Fetch-Site`) → double-submit CSRF → per-IP rate limit → cookie → `session_guard` (refresh при необходимости) → `GET /api/auth/me` → 128-bit one-time ticket (replay store, TTL 60 s, binding user/session/origin). Ответ — только `{ticket, origin, exp}`; `session_id` остаётся в HttpOnly cookie. |
| Ticket exchange | `POST /api/bridge/exchange`: CORS allow-list из `SHELL_MESSAGING_ORIGIN` (exact origin, `Vary: Origin`, credentials omitted) → per-IP rate limit → JSON body → атомарное потребление ticket'а с проверкой origin → 256-bit opaque bridge token (TTL 300 s, `aud=messaging`, session/user из записи ticket'а). `Cache-Control: no-store`, `Referrer-Policy: no-referrer`; replay/expired/missing → `401`, store failure не выдаёт токен. |
| CORS/preflight | `OPTIONS /api/bridge/exchange` — `POST, OPTIONS`, `content-type`, `Access-Control-Max-Age: 600`; `OPTIONS /api/fscp/epoch-check` для messaging origin — `authorization, content-type`. Чужой origin — `403` без CORS-заголовков. `Access-Control-Allow-Credentials` не выдаётся. |
| Epoch-check | `/api/fscp/epoch-check` принимает bridge token на пути messaging origin (`Origin` == allow-listed): `Authorization: Bearer <token>` → verify (`aud`, `exp`, origin) → allow-list scope → `session_guard` (refresh при необходимости, отказ снимает сессию) → `flora-api` с server-side access token. Проверка живой сессии делает logout/истечение немедленным отзывом: отдельный индекс токенов по сессии не нужен, токен живёт ≤5 мин. Cookie+CSRF путь не изменён. |
| Policy/config | `ShellPolicy`: `messaging_origin` (`https://messaging.flora-s.net` для Social, `None` для Gov) и `bridge_limit_per_minute` (30); валидация абсолютного origin; env `SHELL_MESSAGING_ORIGIN` (пусто — выключить), `SHELL_BRIDGE_RATE_LIMIT`; `--check` печатает `bridge=<origin|off> bridge_limit=<N>/min`. |
| Runtime | `ShellState` получил `replay` и `bridge_rate`; `serve_with_pages` строит replay store (Redis по `FLORA_REPLAY_REDIS_URL`, иначе in-memory) только при настроенном messaging origin. Без policy origin или store bridge-маршруты не монтируются (Gov/dev без бриджа — `404`). |

### Архитектурное решение

- **Opaque bridge token в ReplayStore, а не подписанный JWT.** Токен проверяет только shell, messaging origin получает его по HTTPS и предъявляет обратно; подпись не пересекает origin и не требует раздачи ключей. TTL/отзыв — свойства записи store: logout удаляет сессию, и verify падает на проверке живой сессии (`origin_bridge.md` §2–§3, `budgets.md` — ReplayStore fail closed).
- **Exchange привязывает только ticket + origin.** Messaging origin не имеет shell-cookie и session id; обе привязки берутся из записи ticket'а, которую shell и создал. Отдельная функция `consume_bridge_ticket_for_origin` не ослабляет существующий `consume_bridge_ticket` с полным binding'ом.
- **Grant не раскрывает серверное состояние.** `BridgeTicketGrant` — closed DTO из `ticket`/`origin`/`exp`; `user_id` и `session_id` остаются на сервере. `MeResponse` используется только для `userUuid` и не попадает в ticket/token ответы.
- **Bridge выключен без конфигурации.** Gov-политика не имеет messaging origin, поэтому монитирование маршрутов и bearer-путь epoch-check недоступны; Social включает их только вместе с replay store. Ошибка store — `401`/`503`, токен не принимается.
- **`aud=messaging` — allow-list, не ярлык.** `bridge_scope_allows` разрешает ровно `/api/fscp/epoch-check` и префикс `/api/messaging/`; epoch-check дополнительно проверяет `aud`, origin и живую сессию. `/api/messaging/*` proxy — следующий срез, поэтому scope уже зафиксирован, но маршрут пока не смонтирован.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo run -p flora-contracts-schema -- generate --check` | 15 артефактов совпадают |
| `cargo run -p flora-contracts-schema -- check` | 8 схем well-formed; auth/shell green приняты, red отклонены |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p flora-shell` | 220 passed (включая новые bridge/auth-viewer тесты) |
| `cargo test --workspace` | **2586 passed, 0 failed, 7 ignored** |
| `node tools/check_path_names.mjs` | 2 847 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 133 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `pwsh ./tools/validate_architecture_rust.ps1` | 75 crates |
| `python tools/architecture_docs.py --check` | 75+0 crates / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok (0 errors; 30 pre-existing mobile warnings) |

## Slice P6-2b — messaging API proxy (2026-11-24)

- **Вход:** HEAD `66fb6b6` (`p6-2`, P6-2a закоммичен пользователем), в дереве оставались только два обновлённых README contract-артефактов P6-2a — не перезаписывались. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; chat route group, messaging-origin provisioning, `postMessage` и `/messages` не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2b | /api/messaging/* через bridge token | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; chat route group, browser handshake, bootstrap/canary — residual) | гейты ниже | flora-shell::messaging_proxy; ShellState::with_messaging/messaging_rate; MESSAGING_PROXY_ALLOW_HEADERS/_METHODS; SHELL_MESSAGING_PROXY_LIMIT`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Маршрут | `ANY /api/messaging/{*path}` монтируется только при настроенном `SHELL_MESSAGING_ORIGIN`, ReplayStore и `MessagingProxy`; Gov/неполная конфигурация — маршрута нет (`404`). `OPTIONS` обрабатывается внутри того же handler'а. |
| Аутентификация | Только `Origin` == allow-listed messaging origin → `Authorization: Bearer <bridge_token>` → `verify_bridge_token` (`aud=messaging`, TTL, origin) → `session_guard::access_token` по `session_id` из записи токена. Cookie/CSRF/`Origin` в upstream не уходят; bridge token тоже. |
| Upstream | `Authorization: Bearer <access_token>` + `X-Forwarded-For` из `X-Real-IP`/правого hop'а `X-Forwarded-For`, иначе peer IP (та же логика, что TS-прокси; сырые forwarding-заголовки не копируются). Allow-list запросных заголовков: `accept`, `accept-language`, `content-type`, `if-match`, `if-none-match`, `if-range`, `last-event-id`, `range`, `user-agent`, `x-flora-client`, `x-request-id`. |
| Потоковая передача | Тело запроса — `Body::wrap_stream` (без 64 KiB лимита экстракторов: 2 MiB тест), ответ — `Body::from_stream` (SSE/большие media не буферизуются; тест с паузой 800 ms). `GET`/`HEAD` без тела. |
| Ответ | Allow-list: `accept-ranges`, `cache-control`, `content-disposition`, `content-length`, `content-range`, `content-type`, `etag`, `last-modified`, `retry-after`, `x-request-id`; без `set-cookie`/`location`/CSP/upstream-CORS. Если upstream не задал `Cache-Control`, ставится `no-store`. |
| CORS | Preflight — строгий allow-list методов (`GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`) и заголовков; чужой origin — `403` без CORS-заголовков; `Access-Control-Allow-Credentials` не выдаётся. CORS навешивается на все ответы прокси, включая `401/429/502/503`. |
| Fail closed | Нет/битый/просроченный/чужой токен — `401`; отказ refresh удаляет сессию и даёт `401`; недоступность refresh — `503`; недоступный upstream — `502`; path escape (`..`, `%2e%2e`, `%2f`/`%5c` в сегменте, raw `\\`) — `403` до вызова upstream. |
| Лимит | Отдельный fixed-window `SHELL_MESSAGING_PROXY_LIMIT` (default 600/min на IP) не делит bucket с ticket/exchange (`SHELL_BRIDGE_RATE_LIMIT` 30/min); `429` + `Retry-After: 60`. |
| Config | `ShellPolicy::messaging_proxy_limit_per_minute` (+валидация), `ShellState::messaging`/`messaging_rate`, `MessagingProxy::new` (только absolute `http(s)` origin, connect-timeout 5 s, redirects не follow, без total/read timeout), `--check` печатает `messaging_limit=<N>/min`. README `apps/_shared/server` — env-список. |

### Архитектурное решение

- **Прокси — часть bridge, не второй auth edge.** Маршрут существует только вместе с messaging origin и ReplayStore; cookie-путь `/api/messaging/*` на shell origin не вводится, messaging origin не получает shell-cookie. `flora-api` по-прежнему видит только access Bearer.
- **Bridge token — capability, а не identity.** Прокси не доверяет ни `user_id`, ни `session_id` из запроса: обе привязки берутся из проверенной записи токена, а upstream-пользователь выводится upstream'ом из Bearer.
- **Ответственность за буферизацию — на транспорте.** `reqwest` + `Body::wrap_stream`/`from_stream` дают поток в обе стороны; shell не вводит второй лимит размера поверх 37 MiB messaging-лимита, но и не читает тело в память.
- **Заголовки — allow-list в обе стороны.** `Set-Cookie`, `Location`, CSP и `access-control-*` от upstream отбрасываются; CORS, кэш и forwarding-заголовки формирует shell.
- **Отдельный rate-limit для chat-трафика.** Сообщения/списки/медиа — запросоёмкий трафик; общий 30/min bucket сделал бы прокси непригодным. Ticket/exchange остаются на прежнем лимите.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test -p flora-shell` | **237 passed** (16 новых proxy-тестов + client-ip/resolution) |
| `cargo test --workspace` | **2603 passed, 0 failed, 7 ignored** (+17 к P6-2a) |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo run -p flora-contracts-schema -- generate --check` | 15 артефактов совпадают |
| `node tools/check_path_names.mjs` | 2 841 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `pwsh ./tools/validate_architecture_rust.ps1` | 75 crates |
| `python tools/architecture_docs.py --check` | 75+0 crates / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |

### Матрица прокси (Rust E2E, реальный upstream-stub)

- allowed origin + valid token → метод/путь/query сохранены, upstream видит `Bearer access-1`, `X-Forwarded-For`, `x-flora-client`; cookie/CSRF не ушли; CORS + `no-store`.
- `DELETE` с телом и `HEAD` проброшены; 2 MiB upload не обрезан; upstream stream отдаётся без буферизации.
- upstream `Set-Cookie`/`Location` отброшены, `x-request-id`/`content-type` сохранены.
- чужой/отсутствующий `Origin` → `403` без CORS; preflight с чужим методом/заголовком/`cookie` → `403`; валидный preflight → `204` + allow-list.
- missing/битый/просроченный/чужой-origin токен → `401` + CORS; path escape → `403`; нет сессии → `401`; refresh unavailable → `503`; rejected refresh → `401` + сессия удалена; dead upstream → `502`; лимит → `429` + `Retry-After`.
- без messaging origin / без ReplayStore / без `MessagingProxy` — маршрут не смонтирован (`404`).

### Residual (P6-2 не закрыт)

- **Chat route group**: `chat` профиль/`wasm-entry` на messaging origin, Leptos `/messages`, бюджет артефакта.
- **Browser handshake**: iframe/separate-window, `postMessage` ticket/`bridge:renew`/`bridge:lock`, ticket-in-URL absence, cross-tab, logout/account switch — браузерная матрица.
- **Bootstrap**: device keys, approve активным устройством, key-backup restore, wipe shell-origin chat keys, organizer-cache cleanup, shadow chat-kinds discard; canary consumer.
- **Human/infra**: messaging-origin provisioning (DNS/TLS/cookie domain/origin allow-list), Redis HA, security sign-off, 30-day canary, G2.
- `MeResponse` пока не используется страницами; real-data loading, viewer UI и 2FA status — отдельные срезы. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2c — messaging origin + chat route-group bridge (2026-11-24)

- **Вход:** HEAD `66fb6b6` (`p6-2`); рабочее дерево уже содержало срезы P6-2b (не перезаписывались). Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; `postMessage` реализован, но shell-opener страница и bootstrap/FSCP unlock — residual.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2c | messaging origin + /messages + bridge handshake | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; hydration/FSCP unlock/real data/separate-window/provisioning — residual) | гейты ниже | social-messaging-server; social-web-view/messaging; wasm_entry chat feature; bridge.rs; web_chat.rs; MessagingProxy; assets route-group contract; wasm_assets --route-group; tools/p6_2/bridge_e2e.mjs`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Messaging origin | Новый thin binary `apps/social_web/messaging_server` (`social-messaging-server`, 76-й крейт): `/messages` SSR, `/flora-assets/*`, `/health`; никаких cookie-сессий, CSRF, `/api/bridge/*` issuance, `/api/messaging/*` proxy и auth-маршрутов (тест — все `404`). |
| Изоляция | CSP с `connect-src 'self' <shell> [<media>]`, `frame-ancestors <shell>`, `wasm-unsafe-eval`, TT; `Referrer-Policy: no-referrer`, `COOP: same-origin-allow-popups`, `CORP: same-origin`, `no-store`, `Vary: Accept-Language`. Origins валидируются как absolute origin без path/query/userinfo/backslash. |
| Страница | `social_web_view::messaging` (feature `messaging`): SSR-only `/messages`, en/ru/ar, RTL, `data-flora-shell-origin`, `data-flora-bridge=waiting`, статус/счётчик-узлы, empty state; без `data-flora-payload`, без inline script/style. |
| Chat profile | `social-web-wasm-entry` feature `chat` (взаимоисключающ с `hydrate`): тот же facade, без Leptos; `bridge.rs` — закрытый message set (`bridge:ready`/`ticket`/`renew`/`lock`/`logout`), проверка origin+source+shape+ticket pattern+exp окна, exchange URL/body, `BridgeToken` parse, renewal deadline, unread probe; `web_chat.rs` — message listener, CORS exchange, probe `/api/messaging/unread-count`, renewal timer, lock/error-статусы, очистка token/unread. |
| Контракт | Bridge client DTO — generated copy из shell schema в `flora-client-api-contracts` (`BridgeExchangeRequest`, `BridgeToken`); ручной mirror нет. `generate` — 16 артефактов. |
| Assets | `WasmAssets::from_dir_with_route_group` + `serve_from`: shell принимает только `social`, messaging — только `messaging`; имена loader/glue/wasm общие (один crate, два артефакта). `tools/wasm_assets.mjs --route-group` и `--features chat`. |
| Browser harness | `tools/p6_2/bridge_e2e.mjs`: stub flora-api, реальные shell/messaging binaries, shell-origin harness через Playwright interception, iframe `postMessage`; проверки connect→unread=3→lock, wrong-source, ticket-in-URL absence, top-level без shell, no console errors |

### Архитектурное решение

- **Messaging origin — отдельный origin, но не второй auth edge.** Cookie, CSRF, ticket issuance и `/api/messaging/*` proxy остаются на shell; messaging origin знает только shell origin (CSP/render attribute) и не получает ни одного shell-cookie. Validation: `cargo tree`/тесты — на messaging origin нет auth/proxy/bridge-маршрутов.
- **Chat-артефакт без hydration на этом срезе.** Страница SSR-only, поэтому в wasm не входит Leptos и UI повторно не рендерится; entry — тонкий DOM/fetch адаптер вокруг host-тестируемого `bridge.rs`. FSCP/unlock и настоящий chat UI — следующий срез, `chat`-профиль пока не линкует `flora-client-web/fscp` (в бюджете 247 KB gzip).
- **Сообщения — только JSON text + точный source.** Принимается строка от `window.parent`/`window.opener`, чей `origin` равен shell origin из SSR-атрибута; source сравнивается по identity (`Object.is`) без `instanceof Window`, поэтому cross-origin WindowProxy не отбрасывается ошибочно. Ticket валидируется generated DTO (128-bit lowercase hex) и окном `exp`.
- **Renewal — chat → shell.** За 60 s до `exp` chat постит `bridge:renew`; shell отвечает новым `bridge:ticket` тем же каналом. Lock/logout очищают token, таймер и unread; любой отказ exchange/probe — явный `error`-статус, не тихая потеря сессии.
- **Один wasm crate — два route group artifact.** Feature `chat` и `hydrate` взаимоисключающие; manifest route group проверяется на загрузке, поэтому shell не может случайно отдать chat-артефакт и наоборот.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test --workspace` | **2621 passed, 0 failed, 7 ignored** (+18) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 41 passed (3 messaging) |
| `cargo test -p social-web-wasm-entry --features chat` | 14 passed (11 bridge) |
| `cargo test -p social-messaging-server` | 5 passed |
| `cargo test -p flora-client-api-contracts` | 10 passed (2 bridge copy) |
| `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `generate --check` | **16** артефактов |
| `node tools/check_path_names.mjs` | 2 851 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `pwsh validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76+0 crates / 29 decisions |
| `cargo deny check` | ok |
| `wasm_assets --features chat --route-group messaging` | build `39c48c66789fd87a`: loader 14 129 B, glue 21 294 B, wasm 774 573 B raw / **247 205 B gzip** (UI/chat budget ok) |
| `wasm_assets` shell `hydrate,core` (regression) | build `f7e6c5672c78b720`: loader 14 129 B, glue 30 835 B, wasm 1 045 467 B raw / **236 873 B gzip** — route-group/UI budget не вырос |
| `node tools/p6_2/bridge_e2e.mjs` | **Chromium/Firefox/WebKit pass**: connected, status/aria, unread=3, ticket grant + URL absence, self-lock ignored, lock clears unread, top-level `error`, 0 console errors |

### Residual (P6-2 не закрыт)

- **FSCP/unlock и реальный chat UI**: conversations/thread/composer/stickers/voice, device keys/approve/key-backup, `flora-client-web/fscp` в `chat`-артефакте; сейчас `/messages` — SSR-скелет без данных.
- **Shell-opener страница/продуктовый вход в чат**: снаряд harness проверяет iframe-топологию; separate-window (`window.open` + `COOP`) и продуктовый `/messages` redirect/entry — residual.
- **Renewal в браузере** (ждёт 240 s до `exp-60`), auto-lock по истечении token, SSE/real-time, cross-tab и logout ack — unit/следующий E2E.
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2; perf/G2-метрики chat-страницы.
- **Бюджет**: chat-артефакт пока линкует контент shell-view (247 KB gzip), FSCP-профиль и UI-бюджеты — следующий срез. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2d — shell opener `/messages` + renewal/expiry (2026-11-24)

- **Вход:** HEAD `2d5467f` (`p6-2c`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; separate-window и FSCP unlock — residual.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2d | shell `/messages` opener + renewal/expiry | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; separate-window, FSCP unlock/real chat UI, provisioning — residual) | гейты ниже | social_web_server::opener; messages_opener.js; social_web_view::opener; csp frames; chat token-expiry/renewal/acks; E2E opener/harness/expiry`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Shell route | `social_web_server::opener` — `GET /messages`: rollback `SHELL_ROUTE_MESSAGES`, 404 без messaging origin/replay store, живая сессия или `303 /login` + `no-store`, иначе `private, no-store` + `Vary: Cookie`, `noindex`; CSRF берётся из session chrome (fresh mint + `Set-Cookie` при отсутствии cookie). |
| View | `social_web_view::opener` — en/ru/ar, RTL, skip-link, статус-узел `role=status`, iframe messaging origin (`referrerpolicy=no-referrer`, `sandbox=allow-scripts allow-same-origin allow-forms`), `<noscript>`, data-контракт (`data-flora-messaging-origin`/`ticket-path`/`csrf-header`/`csrf`/`opener`). SSR-only: без hydration payload и без shell wasm loader tag. |
| CSP | `csp::content_security_policy_with_frames` + `render_response_with_body_cache_and_frames`: ровно один валидированный `frame-src <origin>`, `frame-ancestors 'none'`, `require-trusted-types-for 'script'` и остальной baseline без изменений; origin-валидатор отвергает path/query/`'self'`/wildcard. |
| Opener script | `apps/social_web/server/src/messages_opener.js` (shell-owned статика): `ETag` + `Cache-Control: no-cache` + `nosniff` + `CORP`; SRI `sha384` в документе считается из тех же байтов. Скрипт валидирует origin+source, свежесть/формат grant, mint только через same-origin ticket path с CSRF-заголовком, без string sinks/`eval`/storage. |
| Chat state machine | Renewal теперь от `exp` **bridge token** (300 s), не тикета (60 s): прежняя привязка давала `renewal_due = now` и немедленный цикл renew→ticket→renew. Добавлены одно retry (`exp-30`), hard lock по `exp` (token/timers/unread очищаются) и однократный re-announce `bridge:ready`, если shell не успел установить listener. |
| Акки | Chat → shell: `bridge:connected` (token живой, proxy ответил) и `bridge:error`; shell→chat набор не расширялся (`ticket`/`lock`/`logout`), inbound ack игнорируются тестом. Opener repaints статус только по этим сообщениям, не по факту выдачи тикета. |
| Chrome/a11y | Opener несёт стандартные landmarks: banner с brand-ссылкой на `/feed`, именованный nav (feed), `main` с h1/статусом/iframe, footer, skip-link; `/messages` добавлен в `ax_smoke` AUTH_ROUTES (структурный гейт требует nav/footer). |
| E2E | `tools/p6_2/bridge_e2e.mjs` — три сценария на движок: real opener (SSR-контракт, ticket, renewal, lock, anonymous→`/login`), harness negatives (self-lock, top-level, ticket-in-URL), expiry (exchange `exp` переписан на +3 s, renew замьючен → lock по истечении). |

### Архитектурное решение

- **Opener — продуктовая точка входа, а не чат.** Shell отдаёт только chrome, CSRF-тикет и iframe; сообщения, ключи и FSCP unlock остаются на messaging origin. Страница SSR-only, поэтому в неё не линкуется ни shell hydration artifact, ни chat-артефакт.
- **CSP расширяется точечно.** `frame-src` получает единственный origin через валидирующий seam; любая другая страница сохраняет `frame-src 'none'`, а `frame-ancestors`/TT остаются baseline. Инлайн-скрипт по-прежнему невозможен: opener — внешний SRI-pinned файл.
- **SRI без build-step.** Скрипт маленький и статический, поэтому хэш считается из `include_str!`-байтов при старте; `ETag` + `no-cache` не дают браузеру смешать старые байты с новым integrity.
- **Renewal живёт по токену, lock — по его `exp`.** Тикет — короткоживущая capability (60 s), токен — сессия бриджа (300 s); renewal по тикету был ошибкой среза P6-2c. При отсутствии нового токена к `exp` чат блокируется и стирает token/timers/unread, а не держит мёртвую сессию (`origin_bridge.md` §3).
- **Shell не узнаёт о состоянии чата косвенно.** `bridge:connected`/`bridge:error` — явные ack; opener не пишет «Connected» только потому, что отправил тикет.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test --workspace` | **2632 passed, 0 failed, 7 ignored** (+11) |
| `cargo test -p social-web-server` | 55 passed (5 opener) |
| `cargo test -p social-web-view --features leptos-ssr` | 41 passed (3 opener) |
| `cargo test -p social-web-wasm-entry --features chat` | 14 passed (bridge renewal/ack/retry) |
| `cargo check -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown` | ok |
| `cargo test -p flora-tokens` | 6 passed (145 keys parity, generated in sync) |
| `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `flora-contracts-schema generate --check` / `check` | 16 артефактов без drift; fixtures green/red |
| `node tools/check_path_names.mjs` | 2 854 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `pwsh validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `npm run test` | 1 083 / 1 084 — известный mobile RN-entry residual |
| `wasm_assets --features chat --route-group messaging` | build `3062c17f91fc4371`: wasm 777 847 B raw / **248 009 B gzip** (budget ok) |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** в Chromium/Firefox/WebKit (включая `/messages` × en/ru/ar), axe 0 critical/serious, Chromium CDP AX tree ok |
| `node tools/p6_2/bridge_e2e.mjs` | **Chromium/Firefox/WebKit pass** — 9 browser-сценариев + server-контракт; 0 console errors |

### Residual (P6-2 не закрыт)

- **Separate-window**: `window.open` + shell `COOP: same-origin-allow-popups` и проверка `event.source === opener`; сейчас opener — iframe-only.
- **FSCP/unlock и реальный chat UI**: conversations/thread/composer/stickers/voice, device keys/approve/key-backup, `flora-client-web/fscp` в chat-артефакте; `/messages` пока SSR-скелет без данных.
- **SSE/real-time**, cross-tab и logout ack (opener умирает при навигационной logout-форме; нужен явный ack-матрикс).
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf-метрики chat-страницы. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2e — separate window + COOP (2026-11-24)

- **Вход:** HEAD `830b787` (`p6-2d`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; FSCP unlock и реальный chat UI не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2e | separate window + COOP | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; FSCP unlock/real chat UI, SSE/cross-tab, provisioning — residual) | гейты ниже | flora-shell OpenerPolicy/FramePolicy; opener popup control; messages_opener.js peer model; web_chat opener cast; messaging COOP unsafe-none; bridge_e2e popup scenario`

### Что сделано

| Часть | Изменение |
| --- | --- |
| COOP seam | `flora_shell::render::OpenerPolicy` (`same-origin` / `same-origin-allow-popups`) + `FramePolicy { frame_src, opener }`; все страницы остаются `same-origin`, `/messages` opener — `same-origin-allow-popups`; мессенджинг `/messages` — `unsafe-none`. |
| Opener UI | `social_web_view::opener`: JS-revealed кнопка `#flora-messaging-popup` (+ локализованная метка) и live-note `#flora-messaging-popup-note` с метками open/blocked; 3 i18n-ключа (148 всего). |
| Opener script | `messages_opener.js`: `window.open(frameUrl, "flora-messaging", ...)` c проверкой origin frame URL, peer-модель «iframe или popup», тикет уходит только `event.source`, mint-цепочка последовательная (single-use тикеты не делятся и параллельный renew не даёт spuriously lock), lock — всем живым peer, popup блокирован — note + iframe продолжает работать, закрытие popup возвращает iframe, `frameLive` не даёт постить в about:blank после detach. |
| Chat | `web_chat::shell_window` больше не использует typed getter для `window.opener`: cross-origin `WindowProxy` не проходит `instanceof Window`; проверка `is_object()` + unchecked cast, дальше те же origin/`event.source` проверки. |
| E2E | `tools/p6_2/bridge_e2e.mjs` — четвёртый сценарий `popup`: real opener → popup connected (`window.opener` есть), renewal из popup, закрытие popup → возврат iframe и повторный handshake, mint failure → lock popup + error на opener, blocked popup; server-контракт проверяет COOP shell и CSP. |

### Архитектурное решение

- **COOP попапа принадлежит попапу.** Замер во всех трёх движках: собственный `COOP` messaging-страницы (включая `same-origin-allow-popups`) обнуляет `window.opener` попапа; `unsafe-none` его сохраняет. Shell opener отдаёт `same-origin-allow-popups` (изоляция shell от чужих opener'ов сохраняется), messaging — `unsafe-none`; запись P6-2c про allow-popups на messaging исправлена.
- **Cross-origin `WindowProxy` — не `instanceof`.** `window.opener instanceof Window` и `dyn_into::<Window>` дают false/None в Chromium/Firefox/WebKit; opener — только цель `postMessage` за origin/`event.source` проверками, поэтому `is_object()` + unchecked cast.
- **Одна chat-поверхность.** Popup открывается вместо iframe: iframe detach-ится и скрывается, при закрытии popup восстанавливается и проходит handshake заново; поздние ticket/lock не постятся в about:blank-замену (`frameLive`).
- **Mint строго последовательный.** Тикет single-use: параллельные `bridge:ready`/`bridge:renew` ставятся в цепочку, а не отвергаются, иначе легитимный второй peer получал бы lock.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test --workspace` | **2632 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-server --lib` | 55 (opener: COOP allow-popups + popup-контракт в HTML) |
| `cargo test -p social-web-view --features leptos-ssr` | 41 (popup control/note, hidden, метки) |
| `cargo test -p social-web-wasm-entry --features chat` | 14 |
| `cargo check -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown` | ok |
| `cargo test -p social-messaging-server` | 5 (COOP `unsafe-none`) |
| `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `flora-contracts-schema generate --check` | 16 артефактов без drift |
| `flora-tokens-generate` | 148 keys / 3 locales |
| `node tools/check_path_names.mjs` | 2 854 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `pwsh validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `npm run test` | 1 083 / 1 084 — известный mobile RN-entry residual |
| Chat artifact | build `b1b5d834070aa17d`: wasm 778 104 B raw / **248 112 B gzip** (budget ok), loader 14 129 B, glue 21 495 B |
| `node tools/p6_2/bridge_e2e.mjs` | **Chromium/Firefox/WebKit pass**, 4 сценария × 3 движка + server-контракт; popup: opener есть, renewal, restore, mint-failure lock, blocked popup; console — только ожидаемый 503 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3 engine, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 16/16 сценариев × 3 engine, 9 routes, рефлоу/axe/XSS green (evidence-only) |

### Residual (P6-2 не закрыт)

- **FSCP/unlock и реальный chat UI**: conversations/thread/composer/stickers/voice, device keys/approve/key-backup, `flora-client-web/fscp` в chat-артефакте; `/messages` — SSR-скелет без данных.
- **SSE/real-time**, cross-tab и logout ack (opener умирает при навигационной logout-форме; нужен явный ack-матрикс).
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf-метрики chat-страницы. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2f — chat data plane: conversations + thread (2026-11-24)

- **Вход:** HEAD `e13dab8` (`p6-2e`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; FSCP unlock, composer и SSE не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2f | chat data plane + conversation list/thread | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; FSCP unlock/compose, SSE/cross-tab, provisioning — residual) | гейты ниже | artifacts/contracts/messaging/chat.schema.json; generated messaging_chat.rs; wasm_entry::chat; web_chat list/thread/read; messaging SSR skeleton; i18n 161; PAGE_CSS chat + tokens`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Контракты | `artifacts/contracts/messaging/chat.schema.json` (version 1): `ConversationListItemDto`, `ConversationsPageDto`, `MessageItemDto`, `MessagesPageDto`, `ServerFrankReceiptDto`, `PostConversationMessageRequest` (client subset, без push previews), `SendMessageResultDto`; 9 green/red fixtures; generator assertion + `messaging_chat_contract` test; generated Rust copy в `flora-client-api-contracts::generated::messaging_chat`. |
| Data layer | `social-web-wasm-entry::chat` — host-testable URL builders (`/api/messaging/conversations[?take]`, `…/{uuid}/messages`, `…/{uuid}/read`), UUID-валидация path-сегмента, status→`ChatError`, разбор closed-контракта, `ConversationRow`/`MessageRow`; thread разворачивается в хронологический порядок. |
| DOM/fetch | `web_chat`: после handshake — список диалогов, клик → тред + `POST …/read` + повторный unread-probe; `textContent`/`createElement` только (нет `innerHTML`, TT не ослаблен); delegated click + retry; revision-guard отбрасывает поздние ответы после lock/renewal; lock/fail очищают список, тред и peer-name. |
| SSR | `/messages` messaging origin: секции списка/треда, peer-name, error/retry, locked-composer panel, `<noscript>`; локализованные `data-flora-label-*` (`locked-preview`, `attachment`, `sender-me/them`, `unread`); 13 новых i18n keys (161). |
| Стили | `PAGE_CSS` — chat-сетка и `.flora-visually-hidden` только на токенах; messaging origin теперь отдаёт `flora_shell::render::stylesheet()` (tokens + component CSS + PAGE_CSS), а не голый `PAGE_CSS`. |
| E2E | `bridge_e2e.mjs`: stub modern messaging API (2 диалога, тред, read, unread 3→0), 4 сценария × 3 движка; проверки списка/треда/read/authorized Bearer/запертого composer/фон `rgb(10, 10, 10)`; axe на chat-странице. |

### Архитектурное решение

- **Контракты — generated, не module-contracts.** Messaging-origin wasm entry — app-крейт; `flora-messaging-contracts` ему недоступен по adjacency. Клиентский срез генерируется из hand-authored схемы в `flora-client-api-contracts` (тот же путь, что auth/feed/bridge), поэтому wire не дублируется ручным mirror.
- **SSR-скелет + data-plane в entry.** Messaging origin не имеет cookie и не может грузить данные SSR-ом; список/тред тянутся браузером через shell bridge с короткоживущим токеном. Локализованные подписи остаются в SSR (`data-flora-label-*`), entry не несёт второй каталог.
- **Fail closed, но bridge не умирает из-за данных.** `401` (истёк/отозван bridge token) — lock и очистка DOM; `403/404/5xx/сеть` — видимая error-строка + retry при живом токене. Read-marker best-effort: его ошибка не скрывает тред.
- **Revision вместо сравнения токена.** Renewal заменяет токен каждые 5 минут; сравнение строк отбрасывало бы легитимные ответы. Счётчик сессии инкрементируется на exchange и lock, поэтому stale-ответы старой сессии не могут перерисовать новую (включая account switch).
- **Composer честно заперт.** Без FSCP unlock нельзя зашифровать сообщение; панель объясняет это и не показывает нерабочих контролов. Отправка ищет только ciphertext-поля контракта в следующем срезе.
- **Почему messaging-страница стала читаемой.** До среза она получала `PAGE_CSS` без `TOKENS_CSS`/`COMPONENT_CSS`: все `var(--flora-*)` были неопределены (чёрный текст на прозрачном фоне). Теперь `stylesheet()` — тот же источник, что у shell-страниц; E2E проверяет вычисленный фон.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated artifacts: 17 file(s) (chat schema Rust copy добавлен), i18n 161 keys / 3 locales.
- Схема БД, публичные HTTP-контракты, FSCP wire/эпохи/backup/franking/группы и векторы не менялись. `/flora-fscp-e2e` применён: FSCP v1/wire и vectors не тронуты; `products/fscp/ts`, `apps/web/lib/fscp` не менялись.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test --workspace` | **2634 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-view --features messaging,leptos-ssr --lib` | 44 (chat-скелет и подписи) |
| `cargo test -p social-web-wasm-entry --features chat` | 19 (+5 data-layer) |
| `cargo check -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown` | ok |
| `cargo test -p social-messaging-server --lib` | 5 (tokens в HTML) |
| `cargo test -p flora-contracts-schema --test messaging_chat_contract` | 2 |
| `cargo test -p flora-client-api-contracts` | 10 |
| `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo run -p flora-contracts-schema -- check` | 9 schema docs; chat green accepted, red rejected |
| `cargo run -p flora-contracts-schema -- generate --check` | 17 артефактов без drift |
| `node tools/check_path_names.mjs` | 2 868 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | 3 host + 3 wasm профиля, feature map exact |
| `pwsh validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm run test` | 1 083 / 1 084 — известный mobile RN-entry residual (`import typeof` в react-native) |
| Chat artifact | build `ff7ac72779b3cda1`: wasm 841 126 B raw / **268 835 B gzip** (budget ok), loader 14 129 B |
| `node tools/p6_2/bridge_e2e.mjs` | **12/12 сценариев × 3 движка + server-contract**: list 2, Bob locked preview + unread 3, thread ["Hello Bob","Encrypted message"] me→them, read POST, unread hidden, Bearer на каждом hop, composer locked, фон `rgb(10,10,10)`; popup/renewal/lock/expiry не регрессировали; console errors 0 |
| axe на chat-странице (E2E) | available, 0 violations, critical/serious 0 (Chromium/Firefox/WebKit) |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3 engine, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | все adoption/No-JS/TT/navigation/mismatch pass × 3 engine; G2 evidence-only |

### Residual (P6-2 не закрыт)

- **FSCP/unlock и compose**: device keys/approve/key-backup, `flora-client-web/fscp` в chat-артефакте, расшифровка `encryptedForMe`, отправка `PostConversationMessageRequest`, медиа/стикеры/голос. Список/тред показывают plaintext legacy-сообщений и localized locked-label для FSCP-envelope.
- **SSE/real-time**, cross-tab и logout ack, пагинация (курсоры в контракте есть, UI берёт первую страницу).
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2g — FSCP unlock + compose/send (2026-11-24)

- **Вход:** HEAD `79a5b5a` (`p6-2f`); срез P6-2g находился в рабочем дереве (не закоммичен) и не перезаписывался. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; SSE/real-time, key-backup upload и bootstrap/approve/wipe не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2g | FSCP unlock + compose/send | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; SSE/cross-tab, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | flora-client-web fscp+bindings; sealed WebFscpKeyStorage; chat_api/chat_crypto; web_chat resolve/composer/send; bridge scope +2 e2e routes; i18n 178; E2E 15/15`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Client profile | `flora-client-web` feature `fscp` подключает orchestration-слой (`flora-client-fscp`: `resolve_fscp_material_on_device`, `E2eApi`, `KeyStorage`, `FscpResolvePorts`/`FscpResolveOptions`, `FscpRetryOptions`), `fscp-client` (`build_fscp_wire_envelope`, `decrypt_fscp_wire_envelope`, `create_initial_fscp_identity`, `derive_agreement_public_key_bytes`, `decode_agreement_public_key_bytes`) и `fscp-crypto::{CryptoError, random::SecureRandom}`. Новый feature `bindings = ["core"]` держит wasm-bindgen JS-экспорты (`facade`, `production_import`, `state*SelfCheck`, `planShadowImport`, `applyShadowImport`) вне rlib-линковки route-group entry. |
| Sealed storage | `web/fscp.rs`: `WebFscpKeyStorage` — `ClientStateEnvelope` kind `fscp.profile`; AAD — нормализованный owner (`account_id`) + origin namespace (`profile_id`); DEK — non-extractable AES-GCM `CryptoKey` в IndexedDB store `keys` по слоту `profile_dek_slot`; `SerialExecutor` (OwnerSerializer, один JS realm), `WebSleeper` (`setTimeout`), `WebSecureRandom` (`WebRng`). Чужой/несовпавший профиль — fail closed без wipe; `clear_all_profiles` — только на `bridge:logout`. |
| E2E transport | `chat_api.rs`: `BridgeE2eApi` над `JsonHttp` — `/api/messaging/e2e/state`, `/api/messaging/e2e/key-backup` (GET/PUT), `/api/auth/me/e2e-public-key` (PUT), `/api/auth/users/{uuid}/e2e-public-key` (GET), `/api/fscp/epoch-check` (POST). Non-2xx → `TransportError::status` (404 не превращается в retry); только peer-key 404 → `Ok(None)`; non-UUID peer отклоняется до запроса; payloads — `serde_json::Value` (своих DTO у messaging-маршрутов нет). |
| Message crypto | `chat_crypto.rs`: `build_text_wire` — frozen v1 envelope (bootstrap epoch, 2 recipients, detached Ed25519 signature, `emit_frank_tag=false`); один и тот же wire уходит в `encryptedForReceiver` и `encryptedForSender` (dual-wire equality); `open_text` — `allow_unsigned_legacy=false`; `peer_key_from_value` — 32-byte base64url agreement key. |
| Data layer | `chat.rs`: `ConversationRow.peer_uuid`, трейт `MessageDecryptor`, `conversation_rows`/`message_rows(..., decryptor)`, `send_message_request`, `parse_send_result`, `send_message_url`. |
| Runtime | `web_chat.rs`: после exchange — resolve (`ready`/`degraded`/`needs password`/`wrong password`/`no backup`/`unavailable`/`error`), повторная отрисовка preview и открытого треда с decryptor; composer-форма видима только на `ready`, отправка резолвит peer key, строит wire, POST в тред, чистит поле; `401` — lock; lock сбрасывает unlock/composer/FSCP-материал; `bridge:logout` стирает sealed-профиль. |
| Bridge | `bridge_token.rs`: `BRIDGE_E2E_MY_PUBLIC_KEY_PATH`, `BRIDGE_E2E_USER_PUBLIC_KEY_PREFIX/SUFFIX`, `bridge_e2e_public_key_path`, `is_canonical_uuid`; scope расширен ровно на две legacy-ручки, совпадение по точной форме (канонический lowercase UUID, без query). `epoch_check::public_router_with` монтирует их через `messaging_proxy::forward` только при messaging origin + store + proxy; `is_forwardable_path` их принимает. `opener::viewer_user_uuid` (session_guard → `AuthUpstream::me`) отдаёт `data-flora-user`; `messages_opener.js` кладёт `userUuid` в ticket; `bridge.rs` принимает тикет только с canonical UUID (иначе сообщение отклоняется). |
| View/i18n | `view/messaging.rs` — панель unlock (статус, форма пароля, ошибка) и форма composer (textarea + send), `data-flora-unlock`; 17 новых ключей `messaging.chat.unlock.*` / `messaging.chat.composer.*` (178 на локаль), `locked_body` переписан; метки unlock/composer вынесены в hidden `LABELS_ID` (tachys лимит 26 атрибутов); `PAGE_CSS` — стили панелей и явные `[hidden] { display: none }`. |
| Tooling | `check_client_web_features.mjs` — `bindings` в expected map, `fscp` с `dep:fscp-crypto`/`dep:flora-client-fscp`; `architecture.toml` adjacency `flora-client-web` → `flora-client-fscp`; `build_flora_client_wasm.ts` собирает `--features ${profile},bindings`; `bridge_e2e_stub.mjs` валидирует структуру v1 wire (prefix/version/sender/conversation/2 recipients/signing fields/franking off/`recipientKeyEnvelope`) без расшифровки; `bridge_e2e.mjs` — сценарий `restore` и проверки unlock/composer/send/decrypt. |

### Архитектурное решение

- **Sealed profile, не plaintext-ключи.** `ClientStateEnvelope` связывает AAD с нормализованным owner'ом и origin namespace, DEK non-extractable, поэтому дамп IndexedDB не даёт открыть материал, а профиль другого аккаунта не читается и не перезаписывается; wipe — только явный logout. Один `OwnerSerializer` в JS realm исключает гонку двух resolve в одной вкладке.
- **Бридж-скоуп — ровно две legacy-ручки.** `/api/auth/*` не становится доступным целиком: path allow-list принимает только точную форму `/api/auth/me/e2e-public-key` и `/api/auth/users/{canonical-uuid}/e2e-public-key`; query/лишние сегменты/неканонический UUID отвергаются до прокси. Иначе публичные ключи пришлось бы дублировать новым messaging-маршрутом и менять серверный контракт.
- **`data-flora-user` — namespace hint, не capability.** Shell передаёт UUID только как имя локального key-профиля; любой запрос всё равно требует bridge token и живую сессию, чужой профиль fail closed. Тикет без hint оставляет чат в `unavailable`, а не подставляет догадку.
- **Resolve-статусы — видимые фазы.** `ready` открывает composer, `degraded` оставляет чтение, `needs/wrong password`, `no backup`, `unavailable`, `error` показывают локализованную причину и не рисуют нерабочих контролов.
- **Wire не менялся.** v1 envelope, bootstrap epoch, два recipients, detached signature, franking off; один конверт на оба dual-wire поля; unsigned legacy отклоняется; сервер хранит и возвращает только ciphertext, расшифровка — на клиенте.
- **`bindings` отделяет фасад от route-group.** Stage 2A wasm-bindgen экспорты не должны протекать в `social_web_wasm_entry`: без feature `bindings` route-group rlib линкует только Rust API, а `wasm_assets` allowlist остаётся закрытым.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` — только adjacency `flora-client-web` → `flora-client-fscp`; validator 76/14. Generated: i18n 178 keys / 3 locales; контрактные схемы, fixtures и TS-артефакты не менялись.
- Схема БД, публичные HTTP-контракты, FSCP wire/эпохи/backup/franking/группы и `documents/test-vectors/**` не менялись; `products/fscp/ts` и `apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| clippy `social-web-wasm-entry --features chat`, `social-web-view --features messaging,leptos-ssr`, `flora-client-web --features fscp,bindings` | ok |
| `cargo test --workspace` | **2635 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 44 |
| `cargo test -p social-web-wasm-entry --features chat` | 30 (+ wasm32 check) |
| `cargo test -p flora-tokens` | 6 (178 keys × 3 locales, parity) |
| `node tools/check_client_web_features.mjs` | map exact (default, bindings, core, fscp); 3 host + 3 wasm профиля; `core` без FSCP; `fscp` wasm 89 crates |
| `node tools/check_path_names.mjs` | 2 871 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 9 schemas / 17 артефактов без drift |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3 engine, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | все сценарии pass × 3 engine, 9 routes, axe 0 |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083 / 1 084 — известный mobile RN-entry residual (`import typeof` в react-native) |
| Chat artifact | build `246fc08f64aaf230`: **1 430 521 B raw / 477 690 B gzip** (`chat` ≤1.3 MB, budget ok) |
| `node tools/p6_2/bridge_e2e.mjs` | **passed 15/15** (3 движка × opener/restore/harness/expiry/popup) + server contract: unlock `ready`, own key published, composer, wire accepted 2 247 B, отправленное расшифровано в треде и preview, restore без backup, lock сбрасывает unlock/composer; axe 0; console — только ожидаемые 404 |

### Residual (P6-2 не закрыт)

- **Real-time и multi-tab**: SSE/real-time, cross-tab Web Locks serializer, logout/renewal ack между вкладками.
- **Key lifecycle**: key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup.
- **Chat UI**: медиа/стикеры/голос, пагинация (курсоры в контракте есть, UI берёт первую страницу).
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` остаётся pilot-фикстурой. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2h — bridge lifecycle: lock/logout ack + idle lease (2026-11-25)

- **Вход:** HEAD `aa744e2` (`p6-2g`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; SSE/cross-tab, key-backup upload и bootstrap/approve/wipe не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2h | lock/logout ack + idle unlock lease | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; SSE/cross-tab Web Locks, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | bridge ack set; messages_opener retry/sealed; idle lease attr+state; web_chat ack/idle; origin_bridge §3/§5/§6; E2E 18/18`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Bridge | `bridge::MESSAGE_LOCKED`/`MESSAGE_LOGGED_OUT` — закрытый chat → shell ack-набор (один ключ, без payload); `bridge::idle_lease_seconds(raw, max)` — разбор SSR-значения с clamp 1..=max. Тесты: acks не принимаются как shell → chat, clamp/дефолт/битые значения. |
| Chat runtime | `lock()` после очистки token/keys/DOM шлёт `bridge:locked` (shell lock, 401/403, expiry); `logout()` шлёт `bridge:logged-out` только после успешного wipe sealed-профиля, ошибка wipe — `bridge:error`; `fail()` остаётся `bridge:error`. Idle lease: таймер от `data-flora-idle-seconds`, перезапуск на `pointerdown`/`keydown`/`focusin`, только при открытых ключах; по истечении FSCP-материал и plaintext-DOM очищаются, composer запирается, `data-flora-unlock=idle`, bridge token остаётся; renewal не открывает ключи автоматически (`IDLE_LOCKED`), пустая отправка unlock-формы резолвит sealed-профиль без пароля. |
| View/i18n | `<main>` получает `data-flora-idle-seconds="300"` (`IDLE_LEASE_SECONDS`), скрытый label-узел — `data-flora-label-unlock-idle`, состояние `UNLOCK_IDLE`; `required` снят с password-поля (пустой unlock валиден для idle). 1 новый ключ `messaging.chat.unlock.idle` × en/ru/ar (179). |
| Opener | `messages_opener.js` принимает `bridge:locked`/`bridge:logged-out`, останавливает mint-цепочку (`sealed`) и repaint-ит opener в error по ack; при mint failure lock повторяется до ack (≤3 попытки, 2 s); явное действие пользователя (открыть/закрыть отдельное окно, перезагрузка) снимает seal и начинает новый handshake. |
| E2E | Harness: `bridge:lock` → `bridge:locked`, `bridge:logout` → `bridge:logged-out`. Новый сценарий `idle`: реальный opener, SSR-атрибут сокращён до 2 s; unlock → отправка wire → ключи закрываются по неактивности (composer hidden, form visible, plaintext отправленного сообщения исчезает, bridge остаётся connected) → пустой unlock → plaintext и composer возвращаются. Opener-сценарий проверяет `data-flora-opener="error"` после ack. |

### Архитектурное решение

- **Ack — часть закрытого контракта, а не свободный JSON.** Chat → shell остаётся набором сообщений ровно с полем `type`: opener принимает only-one-key acks и игнорирует payload. `bridge:logged-out` отправляется после wipe: если IndexedDB не очистилась, shell получает `bridge:error`, а не ложное подтверждение.
- **Lock с retry, затем seal.** Один lost `postMessage` не должен оставлять живую chat-поверхность с мёртвым token. Shell повторяет lock ограниченное число раз; после ack автоматические тикеты прекращаются. Новый handshake возможен только явным действием пользователя (перезагрузка/отдельное окно) — не тихая самоподмена сессии.
- **Idle lease принадлежит SSR, не клиенту.** Порог приходит атрибутом страницы (default/max 300 s = TTL bridge token); клиент может его сократить, но не удлинить. Таймер крутится только при открытых ключах — иначе lock превратился бы в ack/remint-цикл с opener.
- **Lease закрывает ключи, а не bridge.** Спека разделяет bridge token и unlock lease: по неактивности zeroize-ятся FSCP-материал и plaintext DOM, token и список остаются. `IDLE_LOCKED` не даёт renewal-тикету молча вернуть ключи; пользователь явно отправляет unlock (пустой пароль допустим — sealed-профиль открывается локально).
- **Stale repaint не может перезаписать расшифровку.** Idle increment-ит bridge revision (старые ответы отбрасываются), а фоновая перезагрузка помечена `idle_guard`: если пользователь уже начал новый unlock (`IDLE_LOCKED` снят), locked-строки не перерисуются поверх расшифрованных.
- **Почему не auto-remint после lock.** Мёртвый token при живом shell-сеансе неотличим от logout до попытки mint; молчаливая замена скрыла бы потерю сессии. Opener показывает error и ждёт явного действия, как требует `origin_bridge.md` §3/§5.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: i18n 179 keys / 3 locales; контрактные схемы, fixtures и TS-артефакты не менялись.
- Схема БД, публичные HTTP-контракты, FSCP wire/эпохи/backup/franking/группы и `documents/test-vectors/**` не менялись; `products/fscp/ts` и `apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2636 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 44 |
| `cargo test -p social-web-wasm-entry --features chat` | 31 (+ wasm32 check) |
| `cargo test -p social-web-server --lib` | 55 |
| `cargo test -p flora-tokens` | 6 (179 keys × 3 locales, parity) |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 9 schemas / 17 артефактов без drift |
| `node tools/check_path_names.mjs` | 2 871 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | map exact; 3 host + 3 wasm профиля |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083 / 1 084 — известный mobile RN-entry residual |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3 engine, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | все сценарии pass × 3 engine, 9 routes, axe 0 |
| Chat artifact | build `1ce3848d249d2edf`: **1 436 221 B raw / 479 758 B gzip** (`chat` ≤1.3 MB, budget ok) |
| `node tools/p6_2/bridge_e2e.mjs` | **18/18 сценариев × 3 движка + server contract**: opener lock ack (`data-flora-opener=error`), harness lock/logout acks, idle lease 2 s (renewal во время idle не сбрасывает таймер; bridge connected, plaintext drop/restore, empty unlock), прежние opener/restore/expiry/popup сценарии без регрессий; axe 0; console — только ожидаемые 404/503 |

### Residual (P6-2 не закрыт)

- **Real-time и multi-tab**: SSE/real-time, cross-tab Web Locks serializer, logout/renewal ack между вкладками.
- **Key lifecycle**: key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup.
- **Chat UI**: медиа/стикеры/голос, пагинация.
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` остаётся pilot-фикстурой. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2i — cross-tab: Web Locks owner gate + lifecycle channel (2026-11-25)

- **Вход:** HEAD `859fbd1` (`p6-2h`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; SSE/real-time, key-backup upload и bootstrap/approve/wipe не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2i | cross-tab owner gate + lifecycle | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; SSE/real-time, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | WebLocksExecutor; owner lock + scoped wipe; lifecycle channel; stale-renew guard; origin_bridge §3/§6; E2E 24/24`

### Что сделано

| Часть | Изменение |
| --- | --- |
| `flora-client-web` | `WebLocksExecutor` — `OwnerSerializer` через `navigator.locks.request` (`Reflect`, без unstable web-sys); имя `flora.fscp.profile.<owner_norm>`; `lock_name` — чистый хелпер с тестами; in-realm fallback без API/при ошибке запроса/неканоничном owner. `SerialExecutor` остаётся fallback/test-адаптером. |
| Chat runtime | `web_chat` использует `WebLocksExecutor` для resolve и logout wipe (общий owner-лок); same-origin `BroadcastChannel` `flora.messaging.lifecycle.v1` с закрытым набором `profile-wiped`/`session-ended`; peer lock + `bridge:locked` ack; `401/403` на renewal-exchange и proxy завершают сессию и объявляются, истечение токена без ответа — нет; revision-guard отбрасывает поздний renewal-token после lock/peer-события. |
| `lifecycle.rs` | Host-testable модуль: `encode`/`accept`/`applies`, `deny_unknown_fields`, canonical UUID owner, лимит размера; 6 тестов. |
| Docs | `origin_bridge.md` §3 (multi-tab) и §6 (сценарии); `e2e_security.md` — Stage 2B закрывает оговорку, legacy TS residual; `known/security.md` — `fscp-multitab-mutex` закрыт для web Stage 2B, legacy TS до `P6-3a`. |
| E2E | `bridge_e2e` +`--scenarios`; сценарий `tabs` (два таба: Web Lock виден, один identity, decrypt между вкладками, logout → peer lock/wipe + reload `needs-password`); `tabs-renew` (renewal 401 → обе вкладки locked, профиль сохраняется); harness поднимает `SHELL_BRIDGE_RATE_LIMIT` до 600 для функционального среза (лимит покрыт Rust-тестами). |

### Архитектурное решение

- **Owner gate — платформенный, не модульный.** `OwnerSerializer` в `flora-client-fscp` остаётся портом; `flora-client-web` реализует его через Web Locks, поэтому две вкладки одного origin входят в read/decide/write по одной. Имя лока — owner, а не страница: разные аккаунты не блокируют друг друга.
- **Wipe под тем же локом.** Logout не может быть перезаписан отложенным resolve: wipe ждёт owner-лок, а resolve, проснувшийся после wipe, видит пустое хранилище и server `active` → `needs-password`, а не создаёт новый identity.
- **Lifecycle — уведомление, не полномочие.** `BroadcastChannel` доступен любому same-origin документу; подделанное сообщение может только закрыть surface. Поэтому сообщение ничего не разрешает: оно лишь zeroize-ит ключи/plaintext/token и подтверждает lock своему shell.
- **Объявляется только определённое.** Wipe — после успешной очистки; `401/403` — сессия мертва; истечение токена без ответа может быть сетевым сбоем одного таба и не блокирует соседей.
- **Late token безопасен.** Revision bump на lock/peer-событии отбрасывает результат exchange, пришедший после закрытия поверхности.
- **Fallback записан.** Без `navigator.locks` вкладки деградируют к in-realm порядку; это остаточный риск, а не молчаливая подмена.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: i18n 179 keys не менялся; контрактные схемы, fixtures и TS-артефакты не менялись.
- Схема БД, публичные HTTP-контракты, FSCP wire/эпохи/backup/franking/группы и `documents/test-vectors/**` не менялись; `products/fscp/ts` и `apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --tests -- -D warnings` | ok |
| `cargo clippy -p flora-client-web --features fscp -- -D warnings` | ok |
| `cargo test --workspace` | **2636 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-wasm-entry --features chat` | **37** (+ wasm32 check) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 44 |
| `cargo test -p social-web-server --lib` | 55 |
| `cargo test -p flora-client-web --features fscp` | 11 passed, 1 pre-existing host-only failure: `nonce_is_twelve_bytes` использует `WebRng`→js-sys global на non-wasm; тест не менялся в этом срезе |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 9 schemas / 17 артефактов без drift |
| `node tools/check_path_names.mjs` | 2 872 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | map exact; 3 host + 3 wasm профиля; `fscp` wasm 89 crates |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | pre-existing mobile RN-flow entry residual: 3 suites не парсят RN `typeof` import; web-диффу не относится |
| Chat artifact | build `1f6c3d890de00cf9`: **1 463 190 B raw / 485 863 B gzip** (`chat` ≤1.3 MB, budget ok) |
| `node tools/p6_2/bridge_e2e.mjs` | **24/24 сценариев × 3 движка**: `opener`, `restore`, `harness`, `expiry`, `idle`, `popup`, `tabs`, `tabs-renew`; axe 0; console — только ожидаемые 404/503 и собственный 401 в `tabs-renew` |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3 engine, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | green × 3 engine, 9 routes, axe 0 |

### Residual (P6-2 не закрыт)

- **Real-time**: SSE/real-time (broker/cursor/resync) и связанный startup/INP budget.
- **Key lifecycle**: key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup.
- **Chat UI**: медиа/стикеры/голос, пагинация.
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` остаётся pilot-фикстурой; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2j — chat pagination (2026-11-25)

- **Вход:** HEAD `c4c8ecf` (`p6-2i`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; SSE/real-time, key-backup upload, media/voice, bootstrap/approve/wipe не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2j | chat pagination | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; SSE/real-time, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | cursor URLs; rows/cursor state; merged refresh; scroll anchor; SSR controls; i18n 181; E2E 27/27`

### Что сделано

| Часть | Изменение |
| --- | --- |
| `chat.rs` | `conversations_url_with_cursor` / `messages_url_with_cursor`: курсор — единственный дополнительный query value, percent-encoded по RFC 3986 (`%2B`, `%2F`, `%3D`); пустой/control/ >256-байтный курсор — `ChatError::InvalidCursor` до запроса. `conversations_next_cursor`/`messages_next_cursor` считают `hasMore=false` или пустой `nextCursor` концом страниц. `merge_conversation_rows` сохраняет ранее открытые страницы при refresh. |
| Chat runtime | `web_chat` хранит painted rows и opaque cursor отдельно для списка и треда; `request_more_conversations` дописывает страницу без дублей, `request_older_messages` вставляет страницу в начало; один запрос на surface, revision/selection guard отбрасывают ответ после lock/смены чата. Refresh списка (read-marker, renewal, отправка) при открытой второй странице делает merge, а не замену. Вставка старых сообщений сохраняет scroll-анкер. `clear_chat`/`lock_keys`/смена чата сбрасывают rows/cursor и скрывают controls; `hasMore=false` скрывает control. |
| SSR/a11y | `social_web_view::messaging` — кнопки `flora-chat-conversations-more`/`flora-chat-thread-more` (`hidden` по умолчанию), локализованные подписи из скрытого labels-узла; тред получил `tabindex="0"`, потому что CSS делает его скроллируемым (axe `scrollable-region-focusable`). CSS: `.flora-chat__more` делит стиль с `.flora-chat__retry` + disabled-состояние. |
| i18n | `messaging.chat.more_conversations` / `messaging.chat.more_messages` в en/ru/ar; regenerated `libs/flora_tokens/generated/i18n_keys.rs` (181 key, 3 locales); parity-список обновлён. |
| E2E | `bridge_e2e_stub` mode `paging`: две страницы списка и треда с курсорами `chats+1/next==`/`older+1/msg==`, неизвестный курсор — `400`. Сценарий `paging` (реальный opener): страница 1 → control, закодированный cursor в upstream URL, страница 2 → Carol, control скрыт; открытие треда и refresh списка сохраняют вторую страницу и selection; тред `Show older` → строка «Paging older line» встаёт выше, порядок сохраняется, scroll не прыгает; axe 0. |

### Архитектурное решение

- **Курсор принадлежит серверу.** Клиент не разбирает и не собирает курсор: он валидирует размер/control-символы, percent-encode-ит его как одно значение и передаёт обратно; `take` остаётся константой страницы.
- **Пагинация — read-only поверхность.** Новых прав/маршрутов нет: те же `/api/messaging/*` через тот же bridge token, proxy и allow-list; query уже форвардится shell-прокси как `path_and_query`.
- **Refresh не сбрасывает страницы.** Read-marker и renewal обновляют превью/счётчики, поэтому при открытой второй странице первый ответ сливается с уже показанными rows по `conversation_uuid`.
- **Старые сообщения не двигают viewport.** Перед repaint запоминается `scrollHeight/scrollTop`, после вставки scrollTop сдвигается на добавленную высоту.
- **Один in-flight на surface.** Быстрые клики не дублируют страницы, а stale-ответ после lock/смены чата отбрасывается revision/selection guard, как и в data plane.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: только `i18n_keys.rs` (181 key); `design_tokens.rs`/`tokens.css`, контрактные схемы, fixtures и TS-артефакты не менялись.
- Схема БД, публичные HTTP-контракты, FSCP wire/эпохи/backup/franking/группы и `documents/test-vectors/**` не менялись; `products/fscp/ts` и `apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --tests -- -D warnings` | ok |
| `cargo clippy -p social-web-view --features messaging,leptos-ssr --tests -- -D warnings` | ok |
| `cargo test --workspace` | **2636 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-wasm-entry --features chat` | **41** (было 37; +4 cursor/merge) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 44 |
| `cargo test -p social-web-server --lib` | 55 |
| `cargo test -p flora-tokens` | 6 |
| `cargo run -p flora-tokens --bin flora-tokens-generate` | 181 keys / 3 locales; `i18n_keys.rs` regenerated |
| `cargo run -p flora-contracts-schema -- check` | media-signing/feed/messaging chat green fixtures accepted, red rejected |
| `node tools/check_path_names.mjs` | 2 872 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | map exact; `fscp` wasm 89 crates |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| Chat artifact | build `9da014961d36f803`: **1 484 136 B raw / 477 303 B gzip** (`chat` ≤1.3 MB, budget ok); loader 14 129 B, glue 37 240 B |
| `node tools/p6_2/bridge_e2e.mjs` | **27/27 сценариев × 3 движка** (`opener`, `restore`, `harness`, `expiry`, `idle`, `popup`, `paging`, `tabs`, `tabs-renew`); `paging` зелёный × Chromium/Firefox/WebKit; axe 0 critical/serious; console — только ожидаемые 404 |

### Residual (P6-2 не закрыт)

- **Real-time**: SSE/real-time (broker/cursor/resync) и связанный startup/INP budget; пагинация не подменяет live-обновления. **Закрыто срезом P6-2k ниже (agent part).**
- **Key lifecycle**: key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup.
- **Chat UI**: медиа/стикеры/голос.
- **Provisioning**: messaging DNS/TLS/origin allow-list, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` остаётся pilot-фикстурой; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2k — SSE/real-time: shell edge + upstream stream (2026-11-25)

- **Вход:** HEAD `1bc409c` (срез P6-2j в дереве; сообщение коммита `p6-2h`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, media/voice, bootstrap/approve/wipe не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2k | shell SSE edge + chat realtime | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; multi-instance live bus/Redis HA, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | sse open/live/release; sse_upstream; sse_supervisor; `/api/events`; web_chat realtime; E2E 30/30`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Hub | `sse::SseHub` получил live-рассылку: у каждого subject есть `broadcast`-канал (64 кадра) рядом с ring; `open()` в одной критической секции регистрирует receiver и снимает replay-снимок; `release()` удаляет subject после последнего receiver; `SseConnectionGuard` стал владеющим (`Arc<SseHub>`) и освобождает и caps, и replay-entry. |
| Upstream | Новый `flora-shell::sse_upstream`: `SseUpstream`-порт, `ReqwestSseUpstream` (GET `/api/auth/signals/stream`, Bearer, `Accept: text/event-stream`, connect-timeout 5 s, без read-timeout), incremental `Utf8Decoder` (разделённый multi-byte символ не теряется) и `UpstreamParser` (`event`, multi-line `data`, `: ping`, CRLF, неизвестные поля; `id`/`retry` upstream не становятся курсором; кадр >64 KiB — fail closed). Чтение — bounded mpsc (16), закрытие receiver останавливает задачу. |
| Supervisor | `sse_supervisor`: одна upstream-подписка на сессию с refcount/cancel; две вкладки не дублируют события. Реконнект upstream не может переиграть потерянные кадры (у потока нет cursor), поэтому перед новым соединением публикуется один `resync`; мёртвая сессия (`Unauthenticated`) публикует `resync` и останавливается. Retry — экспонента 500 ms → 30 s; cancel снимает задачу. |
| Edge | `GET /api/events`: auth — same-origin `__Host-` cookie или bridge token messaging origin (CORS без credentials); чужой origin `403`, мёртвая сессия/токен `401`, malformed `Last-Event-ID` `400`, caps/connect rate `429`. Cursor — shell `u64`: `Last-Event-ID` внутри окна отдаёт replay, вне окна/впереди — один `resync`. Keep-alive `: ping` 25 s; стрим закрывается через `min(access exp, 300 s)`, клиент переподключается. При отставании live-канала — один `resync` на соединение. |
| Config | `ShellPolicy::sse_connect_limit_per_minute` (default 60, env `SHELL_SSE_CONNECT_LIMIT`, `--check`), `ShellState::sse_rate`/`sse`, `TokenResolver` в `session_guard` (общий refresh-путь для долгоживущих задач). |
| Chat runtime | `web_chat`: поток читается через `fetch` + `ReadableStream` (EventSource не умеет `Authorization`), `TextDecoder(stream)`; `Last-Event-ID` хранится в памяти, reconnect с jitter/backoff, 401/403 — lock. Сигналы — закрытый набор `message`/`resync`/игнор; repaint дебаунсится 250 ms, один refresh за раз (+pending), revision/selection guard. Live refresh треда делает merge и сохраняет older pages вместе с их cursor (`THREAD_PAGED`); preview/список обновляются тем же сигналом. `data-flora-realtime` — `off`/`connecting`/`live`/`retry`; lock/logout/fail останавливают поток и сбрасывают cursor. |
| SSR/view | `social_web_view::messaging` — `data-flora-realtime="off"` в `<main>`, константы фаз; новых видимых строк нет (i18n 181 без изменений). |
| E2E | `bridge_e2e_stub`: `/api/auth/signals/stream` (SSE с `connected`), `/_test/sse` (live-строка + `message`-кадр), `/_test/sse-drop` (обрыв upstream). Сценарий `realtime`: live-строка и preview без collapse, drop → shell reconnect + `resync` refetch, второй сигнал после реконнекта; axe 0. |

### Архитектурное решение

- **Shell — единственный browser-facing SSE edge.** Messaging origin не получает cookie-путь: он презентует bridge token в `Authorization`, поэтому CORS включается без credentials, а upstream видит только Bearer сессии. `flora-api` остаётся browser-free.
- **Один upstream на сессию.** События — per-user сигналы; подписка на вкладку дублировала бы каждый кадр. Refcount держит поток, пока жива хотя бы одна вкладка; последняя отмена освобождает соединение.
- **Cursor принадлежит shell.** Upstream `id` не пробрасывается: окно replay и нумерация — свойство shell. Потеря истории — явный `resync`, а не тихая дыра; клиент перезапрашивает состояние через bridge (explicit resync budget, `budgets.md`).
- **SSE — только сигналы.** Кадр `message` несёт `conversationUuid`/`senderUserUuid`/`sentAt`; plaintext по-прежнему приходит только расшифрованным на клиенте через data plane. Поэтому поток не расширяет E2E-поверхность.
- **Recycle ≤ token TTL.** Долгоживущий стрим не должен переживать access/bridge token: shell закрывает его не позже `exp` (и не позже 300 s), клиент переподключается с `Last-Event-ID` и текущим токеном.
- **Refresh не ломает пагинацию.** Live-обновление треда вставляет новые строки снизу и сохраняет уже загруженные older pages и их cursor; иначе каждое сообщение откатывало бы пейджинг к первой странице.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: ничего нового (i18n 181 key); контрактные схемы/fixtures/TS-артефакты не менялись.
- Публичные HTTP-контракты `flora-api` и схема БД не менялись; FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.
- `/api/events` — shell control-plane маршрут (не `flora-api`), монтируется вместе с supervisor; без него `404`. CORS allow-list — только messaging origin.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2654 passed, 0 failed, 7 ignored** (+18 к P6-2j) |
| `cargo test -p flora-shell` | **258** (+11: hub live/release/bus, upstream parser/utf8, supervisor refcount/resync, edge cursors/lifetime) |
| `cargo test -p social-web-wasm-entry --features chat` | **48** (было 41; +7 cursor/frames/signals/backoff/merge) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 44 |
| `cargo check -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown` | ok |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 9 схем / 17 артефактов |
| `node tools/check_path_names.mjs` | 2 875 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node tools/check_client_web_features.mjs` | map exact; `fscp` wasm 89 crates |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm run test` | 1 083 / 1 084 — известный mobile RN-entry residual (3 suites) |
| Chat artifact | build `223d16270221b6ef`: **1 512 265 B raw / 503 079 B gzip** (`chat` ≤1.3 MB); loader 14 129 B |
| `node tools/p6_2/bridge_e2e.mjs` | **30/30 сценариев × 3 движка** (10 сценариев: `opener`, `restore`, `harness`, `expiry`, `idle`, `popup`, `paging`, `realtime`, `tabs`, `tabs-renew`); `realtime` зелёный × Chromium/Firefox/WebKit; axe 0; console — только ожидаемые 404 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × Chromium/Firefox/WebKit, axe 0 critical/serious |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | green (adoption/mismatch/no-JS/CSP/TT; G2 evidence-only, 9 routes axe 0) |

### Residual (P6-2 не закрыт)

- **Multi-instance:** substrate `SseBus`/Redis replay есть, но live-подписка на bus между shell-инстансами не включалась; Redis HA — infrastructure. Сейчас SSE edge — single-instance (dev/staging).
- **Upstream hub:** `/api/auth/signals/stream` остаётся in-memory хабом `flora-notifications`; multi-instance upstream — отдельный срез.
- **Потребители edge:** chat использует поток; feed/notifications shell-страницы ещё не подписаны на `/api/events`.
- **Остаток P6-2:** key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup, медиа/стикеры/голос, messaging DNS/TLS/provisioning, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2l — multi-instance SSE live relay (2026-11-25)

- **Вход:** HEAD `ee42801` (`p6-2k`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, media/voice, bootstrap/approve/wipe и Redis provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2l | multi-instance SSE live relay | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; Redis HA/provisioning, live-Redis E2E, key-backup upload, media/voice, bootstrap/approve/wipe — residual) | гейты ниже | subject digest; SseBus supports_live/subscribe_live; attach_bus_live; Redis PUBLISH/SUBSCRIBE; FLORA_SSE_REDIS_URL; +4 tests`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Subject digest | `sse::subject_digest` — SHA-256 hex сессии. Локальный map и Redis-ключи (`{prefix}:sse:{digest}`) используют digest; raw session id не попадает ни в ключ, ни в live-кадр. `UserStream` хранит raw subject только для resync-publish. |
| Bus port | `SseBus::supports_live` (default `false`) и `subscribe_live` (default `Unavailable`); `SseLiveFrame { subject, envelope }`, `SseLiveEvent::{Frame, Gap}`, `SseLiveReceiver`. Контракт: receiver отдаёт только чужие кадры, publisher раздаёт свой локально. |
| Hub relay | `SseHub::attach_bus_live` запускает задачу: `subscribe_live` → один `resync` на локальный subject → раздача `Frame`/`Gap`; reconnect с backoff 500 ms → 30 s. `Gap` и каждый успешный (re)connect публикуют cursored `resync` (browser edge отбрасывает `event_id` не выше cursor). Replay-only bus relay не запускает. |
| Redis | `RedisSseBus` хранит `client` и случайный `instance_id`; после RPUSH/LTRIM/PEXPIRE публикует закрытый payload (`subject`, `origin`, `envelope`) в `{prefix}:sse:live`; `subscribe_live` открывает отдельное pub/sub-соединение, читает поток и валидирует payload (`event_id > 0`, plain-token event, digest subject, size ≤ окна, control-free origin); malformed → `Gap`; собственный `origin` → `Own` (без дубля); конец соединения → `Gap`. Live-путь проверяется существующим `redis_bus_is_shared_when_configured` при `FLORA_SSE_REDIS_URL` (два bus-инстанса: кадр доходит до peer hub, replay содержит его). |
| Config | `FLORA_SSE_REDIS_URL` включает bus; `FLORA_SSE_REDIS_PREFIX` (default `flora:<app>`: `flora:social` / `flora:gov`); `FLORA_SSE_REPLAY_TTL_SECONDS` (default `SSE_REPLAY_TTL_SECONDS = 900`). Недоступный Redis — отказ старта; стартовая строка печатает `sse=redis|local`. Без URL — прежний single-instance путь. |

### Архитектурное решение

- **Live relay — часть bus, а не второй edge.** Browser-facing маршрут, cookie/bridge-токен, caps и recycle не менялись; меняется только источник live-кадров для локального fan-out.
- **Кадры не теряются тихо.** Cursor глобальный и продолжает расти при обрыве pub/sub, поэтому пропуск обязан стать явным `resync` (тот же приём, что у upstream-реконнекта), иначе клиент навсегда остался бы на старом состоянии.
- **Свой echo отбрасывается по `origin`.** Publisher уже раздал кадр локальным соединениям; без фильтра каждая вкладка получила бы дубль.
- **Payload закрыт и обезличен.** Redis видит digest субъекта и envelope, но не session id; неизвестные поля, нулевой cursor, битый event и oversize отвергаются как gap.
- **Redis недоступен — fail closed.** Publish в bus возвращает ошибку, supervisor закрывает поток и публикует `resync`; relay переподключается с backoff.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: ничего нового (i18n 181); контрактные схемы/fixtures/TS-артефакты не менялись.
- Публичные HTTP-контракты `flora-api`/схема БД/FSCP wire и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.
- `/api/events` остаётся shell control-plane маршрутом; multi-instance включается только конфигурацией, single-instance default не меняется.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2658 passed, 0 failed, 7 ignored** (+4 к P6-2k) |
| `cargo test -p flora-shell` | **262** (+4: live frame между инстансами ровно один раз; Gap → cursored resync; replay-only bus без relay; закрытый payload/own-echo/zero-cursor/bad-event/oversize) |
| `node tools/p6_2/bridge_e2e.mjs --scenarios realtime` | **3/3 движка** (Chromium/Firefox/WebKit) на пересобранном shell; single-instance realtime без регрессий |
| `node tools/check_path_names.mjs` | 2 876 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 файла, 0 broken, 0 numeric TTL, 0 cross-doc |
| `node --test tools/*.test.mjs` | 178 pass / 0 fail |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 existing + 0 planned / 29 decisions |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |

### Residual (P6-2 не закрыт)

- **Multi-instance E2E на живом Redis** и Redis HA/provisioning — infrastructure/human; в этой среде Redis не поднят, поэтому hub-семантика проверена на in-process bus, а Redis-путь — тестом под `FLORA_SSE_REDIS_URL` (skip без него).
- `/api/auth/signals/stream` остаётся in-memory хабом `flora-notifications`; multi-instance upstream — отдельный срез.
- Feed/notifications shell-страницы ещё не подписаны на `/api/events`.
- key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup, медиа/стикеры/голос, messaging DNS/TLS/provisioning, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2m — notifications data plane + live refresh (2026-11-25)

- **Вход:** HEAD `8b9914b` (`p6-2l`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, media/voice, bootstrap/approve/wipe и Redis provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2m | notification inbox data plane + `/api/events` live refresh | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; feed-edge, signals multi-instance, key-backup upload, media/voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | notifications schema + generated copy; NotificationsUpstream; SSR `/notifications`; `/api/notifications`; notifications_live.js; policy `notifications_limit`; E2E `notify` 3/3`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Contract | `artifacts/contracts/notifications/notifications.schema.json` (`$defs`: `NotificationItemDto`, `NotificationsUnreadDto`, `NotificationsPageDto`; версия `x-notifications-version: 1`) + 6 fixtures; generator assertions и `check`/`generate` wiring; generated Rust copy `flora_client_api_contracts/src/generated/notifications.rs`; contract tests (фикстуры + bare-array parse). |
| Upstream | `flora-shell::notifications_upstream` — `NotificationsUpstream::page` читает `GET /api/auth/notifications` (bare array) и `GET /api/auth/notifications/unread-count` concurrent, body caps 256 KiB / 4 KiB, timeout 5 s, closed DTO; исходы `Loaded`/`Unauthenticated`/`Unavailable`, `Debug` без текста уведомлений. |
| Page | `/notifications` — SSR-only (rows + counter из upstream, `HydrationAttributes::ssr_only`, без wasm-loader), `private, no-store`, `Vary: Cookie`; anonymous/stale — `303 /login`; upstream `401` стирает сессию; `Unavailable` — локализованная retry-страница `503` (`ErrorKind::NotificationsUnavailable`); нет порта — `404` (fail closed). |
| Refresh | `GET /api/notifications` — cookie-only, same-origin (Origin/`Sec-Fetch-Site`), `private, no-store` + `Vary: Cookie` + `nosniff`, fixed-window `SHELL_NOTIFICATIONS_LIMIT` (default 120/min) + `Retry-After`; `401` стирает сессию; upstream fault — `503`. |
| Live script | `notifications_live.js` — shell-owned, SRI/`ETag`/`no-cache`/CORP same-origin; `EventSource('/api/events')`, debounce, one in-flight + queued; на `notification`/`notification_removed`/`resync` — refresh и перерисовка `li`/счётчика/empty через `createElement`/`textContent`; `401` → `/login`; ошибка — локализованная строка `role="status"`. |
| View/i18n | `NotificationsRender`/`NotificationRow` в render-состоянии `PageData` (не payload), plain `<ul>` с `aria-live="polite"`, unread-маркер и счётчик; CSS на токенах; 5 новых ключей × 3 locale (186). |
| Policy | `notifications_limit_per_minute` (default 120), `SHELL_NOTIFICATIONS_LIMIT`, `check_summary`, validation. |

### Архитектурное решение

- **Real per-user rows не живут в hydration payload.** Payload — route-данные; строки inbox'а приходят из upstream только на сервере, страница SSR-only, а live-сигнал вызывает refresh. Иначе клиент рендерил бы данные из подписанного FNV-payload без свежести и с риском расхождения с SSR.
- **`/api/events` остаётся единственным browser-facing источником сигналов.** Скрипт не опрашивает таймером: кадр `notification`/`notification_removed`/`resync` — повод перезапросить состояние; потерянные live-кадры уже превращаются shell'ом в cursored `resync`.
- **Refresh — тот же auth edge, не второй.** Cookie-only маршрут на shell origin, `no-store`, без CORS; bridge token и messaging origin не участвуют.
- **Fail closed.** Нет upstream — страница не смонтирована; upstream сломан — `503` retry вместо пустого inbox; `401` anywhere стирает сессию; refresh лимитируется отдельно от SSE connect.
- **DOM без строковых sink'ов.** Скрипт собирает узлы `createElement`/`textContent` под `require-trusted-types-for 'script'`; `innerHTML`/`eval` в скрипте отсутствуют (contract-test).

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: notifications schema + fixtures + Rust copy; i18n 186 × 3. Публичные HTTP-контракты `flora-api`/схема БД/FSCP wire и векторы не менялись; `/flora-fscp-e2e` применён: wire/эпохи/backup/franking/группы и `products/fscp/ts`/`apps/web/lib/fscp` не тронуты.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2675 passed, 0 failed, 7 ignored** (+17) |
| `cargo test -p flora-shell` | **266** (+4) |
| `cargo test -p social-web-server` | 62 (+7) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 (+1) |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `cargo test -p flora-contracts-schema --test notifications_contract` | 3 |
| `cargo test -p flora-client-api-contracts` | 12 |
| `cargo test -p flora-tokens` | 186 keys × 3 locales |
| `node tools/p6_2/bridge_e2e.mjs --scenarios notify` | **3/3 движка** (Chromium/Firefox/WebKit): SSR rows 3 + `Unread: 2`, no payload/wasm, live row + `Unread: 3`, removal + `Unread: 2`, 0 console errors |
| `node tools/p5_3/hydration_e2e.mjs` | **3/3 движка**: notifications SSR-only, native navigation из hydrated `/people`, RTL; webCi startup 20–67 ms; mobile-low-end 1 951 ms — evidence-only профиль вне бюджета |
| `node tools/p5_3/hydration_e2e.mjs --chromium-only --g2-smoke` | reflow/reduced-motion/focus/axe/xss green, `/notifications` 0/0 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure **30/30** × 3, axe 0 critical/serious |
| `node tools/check_path_names.mjs` | 2 888 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 decisions |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |

### Residual (P6-2 не закрыт)

- **Feed-edge:** у `/api/auth/signals/stream` нет feed-сигнала; страница `/feed` не подписана на `/api/events` до появления upstream-события.
- `/api/auth/signals/stream` остаётся in-memory хабом `flora-notifications`; multi-instance notifications delivery — отдельный срез.
- Real upstream data/per-route p95/TTFB в staging; mobile-low-end профиль hydration — evidence-only (вне бюджета на этой машине, webCi в бюджете).
- key-backup upload (heal) с паролем требует «доказанного» пароля (bootstrap cut); bootstrap/approve/wipe, organizer cache cleanup, медиа/стикеры/голос, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2n — chat voice messages (2026-11-25)

- **Вход:** HEAD `9add486` (`p6-2m`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, images/stickers/video, bootstrap/approve/wipe и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2n | chat voice messages | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; images/stickers/video, HE-AAC transcode, live meter, group voice, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | voice upload DTO; AES-256-GCM asset; FSCP voice block; recorder/playback; CSP microphone/media blob; E2E voice 2/2`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Contract | `artifacts/contracts/messaging/chat.schema.json` + `UploadVoiceAssetResultDto` (closed, `voiceAssetUuid`/`contentType`/`durationMs`, `durationMs` ≥ 1), 2 fixtures, `flora_contracts_schema` inventory/test, generated `messaging_chat` copy и реэкспорт. |
| FSCP model | `fscp-client::plaintext`: typed `FscpMessageBlock` сериализуется/парсится camelCase (`rename_all_fields`), `waveform` — `Vec<f64>` как в TS SoT; `FscpDecryptedWire`/`FscpGroupDecryptedMessage` остаются `PartialEq` (f64 не `Eq`). Bytes конверта не менялись. |
| Asset crypto | `chat_media` — AES-256-GCM file key (32 B key / 12 B nonce из `SecureRandom`), canonical base64url, лимиты 14 MiB / 30 min, quantize 0..=11, bucket 48 bars, `m:ss`, playback MIME fallback. |
| Wire | `chat_crypto::build_voice_wire` — frozen v1 envelope с `blocks`-payload `kind: voice` (`assetUuid`/`durationMs`/`waveform`/`contentType`/`encryption aes-gcm`); `open_message`/`decrypted_message` возвращают text + первый voice-блок; `build_text_wire` сохранён. |
| Chat data plane | `chat::VoiceMessage`/`DecryptedMessage`; `message_rows`/`conversation_rows` понимают voice, preview — локализованный voice label; `voice_upload_url`/`voice_asset_url` с UUID-guard; send request несёт `voiceAssetUuids`. |
| Recorder/UI | SSR: mic-кнопка, recording-panel (статус/стоп/удалить), voice-labels node; entry: `MediaRecorder` (mono, no AGC/NS/echo cancellation, 128 kbps), таймер, авто-стоп на 30 min, `decodeAudioData` → 84 бара, encrypt → multipart upload → FSCP block → send, cancel без сети; bubble: play/pause, 48 баров, duration, fetch-on-play, decrypt, `blob:` audio, bounded object-URL cache; lock/idle/logout отменяют take и отзывают URLs. |
| CSP/Permissions | messaging `media-src … blob:`; `MESSAGING_PERMISSIONS_POLICY` (`microphone=(self)`); shell opener делегирует микрофон messaging origin (`microphone=(self "<origin>")` + `allow="microphone"`; сам opener capture не использует), `FramePolicy::permissions_policy`. |
| i18n | 12 ключей × 3 locale (198); `messaging.chat.voice.recording` — сырой template с `{duration}`, форматируется entry. |
| E2E | Stub: multipart parser, `POST/GET /api/messaging/voice-assets`, bind ассета в send (`voiceBinding`), state map; harness: `voice` scenario с fake microphone (Chromium/Firefox), upload/play/cancel/axe. |

### Архитектурное решение

- **Voice — это блок уже существующего plaintext, а не новый wire.** Конверт остаётся frozen v1 (два recipient, подпись); меняется только payload, который TS и Rust уже описывают (`documents/security/fscp.md` §plaintext blocks). Ключ ассета не переиспользует `messageKey`.
- **Сервер не видит ни plaintext, ни file key.** Ciphertext грузится в существующую opaque-ручку через bridge; `contentType` в FSCP-блоке — исходный контейнер рекордера, а не `application/octet-stream` загрузки. Это совместимо с legacy TS и даёт правильный MIME при проигрывании.
- **Декрипт — только по действию пользователя.** Bubble не тянет ассеты при рендере: payload даёт метаданные/волну, байты приходят на первый play. Это сохраняет ленту дешёвой и не создаёт второй plaintext-кэш; object URLs ограничены 8 и отзываются на lock/смену чата.
- **Запись не блокируется декодированием.** Если браузер не умеет декодировать свой контейнер, волна пустая, но сообщение уходит; отправка ограничена серверными лимитами (14 MiB/30 min) и локализованной ошибкой.
- **Микрофон — узкая делегация.** Baseline `microphone=()` остаётся для всех страниц; только `/messages` (shell) перечисляет messaging origin, а messaging origin разрешает `microphone=(self)`. Никакого `Permissions-Policy`-ослабления на других shell-страницах.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: messaging contract (18 артефактов), i18n 198 × 3. Публичные HTTP-контракты `flora-api`/схема БД/FSCP wire и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён: wire/эпохи/backup/franking/группы не тронуты.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2677 passed, 0 failed, 7 ignored** (+2 host) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **54** (+8) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server` | 62 |
| `cargo test -p social-messaging-server` | 6 (+1) |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `cargo test -p flora-contracts-schema --test messaging_chat_contract` | 2 (+1) |
| `cargo test -p flora-tokens` | 198 keys × 3 locales |
| `node tools/check_path_names.mjs` | 2 891 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `node tools/check_fscp_purity.mjs` | 0 violations (3 crates, 59 files) |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 decisions |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | ok (duplicate-version warnings only) |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `node tools/p6_2/bridge_e2e.mjs` | **35/35 ran зелёные** (12 сценариев × 3; `voice` — Chromium/Firefox, WebKit skipped): upload multipart 13–23 KB, duration 1.3 s, `voiceBinding=bound`, wire `none`, 48 баров, play → fetch → decrypt → `audio.paused=false`, cancel без второго ассета, axe 0 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure 30/30 × 3, axe 0 |
| `node tools/p5_3/hydration_e2e.mjs` | 3/3 движка, все функциональные сценарии pass; mobile-low-end 1 942–1 984 ms — evidence-only вне бюджета, webCi 25–66 ms |
| `node tools/p5_3/hydration_e2e.mjs --chromium-only --g2-smoke` | reflow/reduced-motion/focus/axe/xss green |
| Chat artifact | `2acac3d8613ab107` 1 624 964 B raw / **538 079 B gzip** (`chat` ≤1.3 MB) |

### Residual (P6-2 не закрыт)

- Images/video/stickers и групповой голос; live-метр уровня при записи; HE-AAC transcode (shell шлёт browser-native контейнер, native parity — P7-4); WebKit recording E2E (нет fake capture) — playback/UI там покрыты общими сценариями без записи.
- key-backup upload (heal) с паролем требует «доказанного» пароля (bootstrap cut); bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2o — chat photos (2026-11-25)

- **Вход:** HEAD `d9971ec` (`p6-2n`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, video/stickers, bootstrap/approve/wipe и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2o | chat photos | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; video/stickers/collages, FRC-I web decode, HE-AAC/native parity, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | image upload DTO; AES-256-GCM photo asset; FSCP image block; canvas re-encode; on-demand photo bubble; CSP `img-src blob:`; E2E photo 3/3`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Contract | `artifacts/contracts/messaging/chat.schema.json` + `UploadImageAssetResultDto` (closed, `imageAssetUuid`/`contentType`), 2 fixtures, `flora_contracts_schema` inventory/test, generated `messaging_chat` copy и реэкспорт. Схема остаётся `x-messaging-version: 1` (аддитивный экспорт существующей ручки). |
| Asset crypto | `chat_media` — тот же AES-256-GCM envelope (`AssetKey`); лимиты 5 MiB (upload) / 24 MiB (вход пикера, до декода); JPEG-перекодирование q0.85, длинная сторона ≤2048; MIME-политика: пикер `jpeg/png/webp`, рендер `jpeg/png/webp/gif`, FRC-I — unsupported label. |
| Wire | `chat_crypto::build_image_wire` — frozen v1 envelope с `blocks`-payload `kind: image` (`assetUuid`/`contentType`/`encryption aes-gcm`); voice/text сборка вынесена в общий `build_blocks_wire`; `decrypted_message` возвращает все image-блоки в порядке payload. |
| Chat data plane | `chat::ImageMessage`; `MessageRow.images`, preview «Фото» для image-сообщений; `image_upload_url`/`image_asset_url` с UUID-guard; send request несёт `imageAssetUuids`. |
| Picker/UI | SSR: photo-кнопка, hidden `<input type=file accept="image/jpeg,image/png,image/webp">`, photo-labels node; entry: `createImageBitmap` → canvas 2d → `toBlob('image/jpeg')` (EXIF-ориентация применяется декодером, метаданные срезаются) → encrypt → multipart upload → FSCP block → send; ошибки `photo.too_large`/`photo.unsupported`/`composer.error`; lock/idle/logout отменяют отправку и отзывают URLs. |
| Bubble | «Открыть фото» в ячейке; первое открытие фетчит ciphertext через bridge, расшифровывает и ставит `blob:` URL в `<img>`; bounded object-URL cache (8) с возвратом вытесненной ячейки в idle; повторный рендер/пагинация восстанавливают уже открытые фото из кэша; lock/смена чата отзывают всё. |
| CSP | messaging `img-src 'self' blob:` (уже был для media) закреплён тестом; `Permissions-Policy` не расширялась — файловый пикер не требует camera. |
| i18n | 6 ключей × 3 locale (204): `photo.preview/pick/load/too_large/unsupported/unavailable`. |
| E2E | Stub: `POST/GET /api/messaging/image-assets`, bind ассета в send (`imageBinding`), state map; harness: `photo` scenario — реальный клик по кнопке → `filechooser` → 1×1 PNG → upload/send/bubble/open/axe. |

### Архитектурное решение

- **Фото — блок уже существующего plaintext, а не новый wire.** Конверт остаётся frozen v1; `imageAssetUuids` в send-запросе — серверная привязка для GC/проверки владения, рендер опирается на FSCP-блок.
- **Браузер не отправляет исходный файл.** Canvas-проход применяет EXIF-ориентацию, срезает метаданные (включая GPS) и укладывает ассет в серверный лимит. Исходные байты не покидают страницу.
- **Сервер не видит ни plaintext, ни file key.** Ciphertext идёт в существующую opaque-ручку через bridge-proxy; `contentType` в блоке — контейнер, который произвёл shell (`image/jpeg`).
- **Декрипт — только по действию пользователя.** Открытие треда не качает все фото; payload даёт только метаданные. Object URLs ограничены 8, вытеснение возвращает ячейку в «открыть», lock/смена чата отзывают URLs.
- **FRC-I — native-only.** Web shell не декодирует FRC-I и честно показывает unsupported-статус; parity — P7-4, как и HE-AAC.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: messaging contract (18 артефактов), i18n 204 × 3. Публичные HTTP-контракты `flora-api`/схема БД/FSCP wire и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён: wire/эпохи/backup/franking/группы не тронуты.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2677 passed, 0 failed, 7 ignored** (chat-фичи не входят в default workspace run) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **58** (+4: image wire open, photo-row/preview, photo MIME split, photo scaling) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server` | 62 |
| `cargo test -p social-messaging-server` | 6 (CSP `img-src blob:` assert) |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `cargo test -p flora-contracts-schema --test messaging_chat_contract` | 2 |
| `cargo test -p flora-tokens` | 204 keys × 3 locales |
| `node tools/check_path_names.mjs` | 2 893 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `node tools/check_fscp_purity.mjs` | 0 violations (3 crates, 59 files) |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 decisions |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `node tools/p6_2/bridge_e2e.mjs` | **38/38 ran зелёные** (13 сценариев × 3; WebKit `voice` skipped без fake capture): picker → `filechooser` → PNG, multipart `contentType=image/jpeg`, файл — `application/octet-stream`, `imageBinding=bound`, wire `none`, ciphertext не содержит PNG-сигнатуры, `photoCell`, «Open photo», fetch `GET /api/messaging/image-assets/{uuid}`, `img.src=blob:` с `naturalWidth>0`, preview «Photo», axe 0 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure 30/30 × 3, axe 0 |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 3/3 движка, функциональные сценарии pass; G2 reflow/reduced-motion/focus/axe/xss green |
| Chat artifact | `f1c19573a419ebbf` 1 675 264 B raw / **536 243 B gzip** (`chat` ≤1.3 MB) |

### Residual (P6-2 не закрыт)

- Video/stickers и multi-photo коллажи (grid — P6-4); FRC-I decode в web shell (native-only codec; parity — P7-4); HE-AAC transcode; live-метр записи; групповой голос/фото; WebKit recording E2E (нет fake capture).
- key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **Коммитов нет; production chat cut не объявлен.**

## Slice P6-2p — chat video (2026-11-25)

- **Вход:** HEAD `dd9bbd6` (`p6-2o`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; key-backup upload, stickers/collages, bootstrap/approve/wipe и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2p | chat video | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; stickers/collages, FRC-V/FRC-I web decode, HE-AAC/native parity, group video, WebKit video E2E, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | video upload DTO; AES-256-GCM video asset; FSCP video block; canvas transcode 1280 px; on-demand video bubble; E2E video + transcode 4/4`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Contract | `artifacts/contracts/messaging/chat.schema.json` + `UploadVideoAssetResultDto` (closed, `videoAssetUuid`/`contentType`), 2 fixtures, `flora_contracts_schema` inventory/fixtures/test, generated `messaging_chat` copy и реэкспорт. Схема остаётся `x-messaging-version: 1` (аддитивный экспорт существующей ручки `/api/messaging/video-assets`). |
| Asset crypto/policy | `chat_media` — тот же AES-256-GCM envelope (`AssetKey`); лимиты 36 MiB (server), 100 MiB (input), 25 MiB (send), 5 min; MIME-политика: picker `video/mp4|quicktime|webm`, bubble `webm|mp4|quicktime|ogg`, FRC-V — unsupported label; размеры transcode — чётные, длинная сторона ≤1280. |
| Wire | `chat_crypto::build_video_wire` — frozen v1 envelope с `blocks`-payload `kind: video` (`assetUuid`/`contentType`/`durationMs`/`width`/`height`/`encryption aes-gcm`); `build_blocks_wire` принимает video; `decrypted_message` возвращает первый video-блок в порядке payload. |
| Chat data plane | `chat::VideoMessage`; `MessageRow.video`, `DecryptedMessage.video`; preview «Видеосообщение» и fallback по `videoAssetUuids`; `video_upload_url`/`video_asset_url` с UUID-guard; `send_message_request` несёт `videoAssetUuids`. |
| Pick/transcode | SSR: video-кнопка, hidden `<input type=file accept="video/mp4,video/quicktime,video/webm">`, video-labels node; entry: проверка MIME/размера → `<video>` metadata probe → MP4/MOV или >25 MiB перекодируются canvas `captureStream` + Web Audio destination + `MediaRecorder` (AV1→VP9→VP8, 1.5 Mbps/96 kbps) → AES-GCM → multipart upload → FSCP block → send; ошибки `video.too_large`/`video.too_long`/`video.unsupported`/`composer.error`; lock/idle/logout отменяют отправку и отзывают URLs. |
| Bubble | «Открыть видео» + длительность в ячейке; первое открытие фетчит ciphertext через bridge, расшифровывает и ставит `blob:` URL в `<video controls preload="metadata" playsinline>`; bounded object-URL cache (4) с возвратом вытесненной ячейки в idle; повторный рендер/пагинация восстанавливают уже открытые клипы; lock/смена чата отзывают всё. |
| CSP/i18n | `media-src 'self' blob:` уже покрывает `<video>`; `Permissions-Policy` не расширялась. 7 ключей × 3 locale (211): `video.preview/pick/load/too_large/too_long/unsupported/unavailable`. |
| E2E | Stub: `POST/GET /api/messaging/video-assets`, bind ассета в send (`videoBinding`), state map; harness: `video` — клип записывается в page context (canvas+MediaRecorder) → реальный file chooser → upload/send/bubble/open; `video-transcode` — те же байты с `video/mp4`, элемент декодирует контент, recorder выдаёт WebM. |

### Архитектурное решение

- **Видео — блок уже существующего plaintext, а не новый wire.** Конверт остаётся frozen v1; `videoAssetUuids` в send-запросе — серверная привязка для GC/проверки владения, рендер опирается на FSCP-блок. Байты и ключ не видит сервер: ciphertext идёт в существующую opaque-ручку через bridge-proxy.
- **Транскод — на клиенте.** MP4/MOV не уходят как есть: canvas-проход даёт предсказуемый размер/контейнер, срезает метаданные и укладывает клип в лимит; WebM ≤25 MiB идёт без перекодирования. Если `MediaRecorder` нет, небольшой клип отправляется напрямую, иначе — локализованный unsupported-статус.
- **Открытие — только по действию пользователя.** Тред не качает все клипы; payload даёт метаданные, object URLs ограничены 4 и отзываются на lock/смену чата.
- **FRC-V — native-only.** Web shell не декодирует FRC-V и честно показывает unsupported-статус; parity — P7-4, как HE-AAC.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: messaging contract (18 артефактов), i18n 211 × 3. Публичные HTTP-контракты `flora-api`/схема БД/FSCP wire и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён: wire/эпохи/backup/franking/группы не тронуты.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2677 passed, 0 failed, 7 ignored** (chat-фичи не входят в default workspace run) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **63** (+5: video MIME/transcode policy, video geometry, video duration, video wire/row, video binding) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server -p social-messaging-server` | 62 + 6 |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `cargo test -p flora-contracts-schema --test messaging_chat_contract` | 2 |
| `cargo test -p flora-tokens` | 211 keys × 3 locales |
| `node tools/check_path_names.mjs` | 2 895 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `node tools/check_fscp_purity.mjs` | 0 violations (3 crates, 59 files) |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 decisions |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `node tools/p6_2/bridge_e2e.mjs` | **42/42 ran зелёные** (15 сценариев × 3; WebKit `voice`/`video`/`video-transcode` skipped): `video` — клип ≈2.5 KB → multipart `contentType=video/webm`, `durationMs≈738`, файл `application/octet-stream`, ciphertext не содержит WebM-сигнатуры, wire `none`, `videoBinding=bound`, bubble «Open video», fetch `GET /api/messaging/video-assets/{uuid}`, `<video src=blob:>` с `videoWidth>0`, preview «Video message»; `video-transcode` — MP4-декларация → recorder выдаёт `video/webm`; axe 0; прежние 13 сценариев без регрессий |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX structure 30/30 × 3, axe 0 |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 3/3 движка, функциональные сценарии pass; G2 reflow/reduced-motion/focus/axe/xss green |
| Chat artifact | `37832ddf93c87496` 1 738 595 B raw / **569 583 B gzip** (`chat` ≤1.3 MB) |

### Residual (P6-2 не закрыт)

- Stickers и multi-photo коллажи (grid — P6-4); FRC-V/FRC-I decode в web shell (native-only codecs; parity — P7-4); HE-AAC transcode; live-метр записи; групповой голос/фото/видео; WebKit recording/video E2E (нет MediaRecorder video).
- key-backup upload (heal) с паролем, bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. Production chat cut не объявлен; изменения волны не закоммичены.

## Slice P6-2q — chat photo collage + composer photo stage (2026-11-26)

- **Вход:** HEAD `21f4536` (`p6-2p`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; stickers, share export, bootstrap/approve/wipe, key-backup upload и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2q | chat photo collage + composer photo stage | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; stickers, media hardening/share export, voice/video collage, group media, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | multi-select picker; staged grid; plural wire; one message with N image blocks; grid bubble; E2E collage 2/2`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Composer | Скрытый photo-input получил `multiple`; выбор больше не отправляется сразу, а декадируется и раскладывается в stage (`#flora-chat-photo-stage`): до `MAX_COLLAGE_PHOTOS = 4` превью-ячеек, у каждой — remove-контрол; stage send/clear явные, `aria-busy` на форме на время кодирования/отправки. |
| Wire | `chat_crypto::build_image_collage_wire` собирает `FscpMessagePlaintext { kind: "blocks" }` с N `image`-блоками в порядке выбора; `build_image_wire` — обёртка над ним для одного фото. Пустой/превышающий cap slice — `CollageSize` (не усекается молча). |
| Send | `chat::send_message_request` принимает `&[String]` image-uuids; одно сообщение связывает все загруженные ассеты, порядок блоков совпадает с порядком uuid. `fill_placeholders` заполняет `{count}`/`{index}` из SSR-шаблонов. |
| Bubble | `append_photos` нумерует ячейки при коллаже: hidden label и open-кнопка получают `{index} of {count}` (`Open photo 1 of 2`); одно фото сохраняет прежние `Photo`/`Open photo`. |
| Clear paths | Stage сбрасывается (blob URLs отзываются) на send, смене чата, idle-lock, shell lock и logout/account switch. |
| i18n | 8 ключей × 3 locale (219): `photo.stage/send/send_many/clear/remove/limit/load_item/preview_item`. `i18n_keys.rs` перегенерирован. |

### Архитектурное решение

- **Коллаж — не новый wire.** Frozen v1 plaintext уже допускает несколько `image`-блоков, а TS SoT группирует подряд идущие image-блоки в превью; Rust-рендер уже принимал `Vec<ImageMessage>`. Срез добавляет только отправительскую половину и нумерацию ячеек.
- **Превью — это перекодированный JPEG, а не исходник.** Picker по-прежнему прогоняет каждый файл через `createImageBitmap`/canvas (EXIF-ориентация, 2048 px, q0.85), поэтому stage хранит только bounded JPEG, а исходные байты и метаданные не покидают браузер. Object URLs живут до remove/clear/lock.
- **Один коллаж — одно сообщение.** Фото не отправляются по одному при выборе: пользователь видит stage и отправляет один FSCP-конверт с N блоками и N `imageAssetUuids`; частичный upload-провал не создаёт неполное сообщение — stage остаётся для retry.
- **Cap 4 — продуктовый лимит композера.** Сервер принимает массив любой длины, но grid-превью и burst upload остаются предсказуемыми; cap применяется в `collage_slots` до кодирования и повторно в wire-builder.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Generated: i18n 219 × 3. Публичные HTTP-контракты `flora-api`, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2677 passed, 0 failed, 7 ignored** (chat-фичи не входят в default workspace run) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **66** (+3: collage slots, placeholder fill, collage wire) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server -p social-messaging-server` | 62 + 6 |
| `cargo test -p flora-tokens` | 6 (219 keys × 3) |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 895 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — известный mobile RN-entry residual |
| `node tools/p6_2/bridge_e2e.mjs` | **48 results = 16 сценариев × 3**: 45 ran зелёные; WebKit `voice`/`video`/`video-transcode` skipped (нет fake capture/MediaRecorder video). `photo` — stage 1 ячейки → send → upload → bubble; `collage` — 3 файла → stage 3 blob-превью с `naturalWidth>0` → remove одной → 2 ячейки → send → 2 uploads → один sent с 2 uuid → `Open photo 1 of 2`/`2 of 2`, обе открываются и рисуются `blob:`; axe 0; console — только ожидаемые 404 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX 30/30 × 3, axe 0 |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 3/3 движка; G2 reflow/reduced-motion/focus/axe/xss green |
| Chat artifact | `e4402dcc423243bc` 1 754 647 B raw / **575 407 B gzip** (`chat` ≤1.3 MB) |

### Residual (P6-2 не закрыт)

- Stickers (нет wire-kind: frozen v1 hardening сводит `sticker` к `unknown`; нужен product/wire-решение), collage multi-photo сверх 4, voice/video-коллажи с фото, media hardening/signed URL и DOM-to-image share export — P6-4; FRC-V/FRC-I decode в web shell (native-only codecs; parity — P7-4); HE-AAC transcode; live-метр записи; групповой голос/фото/видео; WebKit recording/video E2E.
- key-backup upload (heal) с паролем (blocked: нужен proven-password seam, bootstrap cut), bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**

## Slice P6-2r — voice recording live level meter (2026-11-26)

- **Вход:** HEAD `f7126d8` (`p6-2q`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; stickers/share export, bootstrap/approve/wipe, key-backup upload и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2r | voice recording live level meter | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; stickers, media hardening/share export, voice/video collage, group media, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | TS-parity level math; analyser graph on the click gesture; 48-bar scrolling meter; E2E voice 2/2 + media 12 ran`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Level math | `chat_media` получил TS-parity формулы: `wave_level_from_peak` (floor 0.12), `peak_from_float`/`peak_from_bytes`, gain 2.4, `scrolling_levels` (последние N уровней + подъём тихой формы к 0.78); константы `VOICE_LIVE_METER_INTERVAL_MS = 60`, `VOICE_LIVE_METER_GAIN`, `VOICE_LIVE_METER_BARS = 48`. |
| Recording graph | В `web_chat` добавлен `RecordingMeter` (`AudioContext` + `MediaStreamAudioSourceNode` + `AnalyserNode` + interval-closure). Контекст создаётся и `resume()`-ится в click-жесте до `getUserMedia`; анализатор подключён только к source, к destination не подключён. |
| Sampling | Каждые 60 ms читается float-окно 1024, при нулевом float-пике — байтовое окно (TS fallback); уровень умножается на gain, клампится, кладётся в bounded-окно (96) и рисуется 48 барами `data-level` `0..=11`. |
| Cleanup | Граф закрывается на stop, cancel, естественном лимите 30 минут, idle/shell lock и смене аккаунта; после send/cancel метра нет и панель скрыта. |
| View/CSS | `#flora-chat-voice-meter` (`flora-chat__wave flora-chat__recorder-wave`, `hidden`, `aria-hidden="true"`) внутри панели записи; CSS — токены `--flora-accent`/`--flora-grid-step`, без inline-стилей; i18n не менялся. |

### Архитектурное решение

- **Метр — только индикация.** Отправляемый `waveform` по-прежнему строится из декодированного после stop файла (84 точки), а live-значения никуда не уходят: wire, `waveform`-payload и байты ассета не меняются.
- **TS parity, а не второй алгоритм.** Формулы `voice_waveform.ts` (`waveLevelFromPeakAbs`, `measurePeakFrom…`, `boostLiveWaveformForDisplay`, `buildScrollingInlineWaveform`) перенесены в host-testable `chat_media`; DOM-код только читает окно и пишет `data-level`. Ширина 48 баров вместо 84 — ограничение панели композера, шкала и скроллинг те же.
- **Жест и autoplay.** `AudioContext` создаётся в click-обработчике до промпта микрофона и `resume()`-ится там же; создание контекста после `getUserMedia` могло оставить его suspended. Отказ `AudioContext`/узла/панели не блокирует запись — take идёт без метра.
- **Нет второго аудио-пути.** `AnalyserNode` подключён только к source: нет выхода в destination, нет эха и повторного захвата. Граф и interval закрываются на всех путях завершения записи, включая cross-tab lock и logout.
- **CSP/TT.** Барам не пишутся inline-стили: высота — класс `[data-level]` в stylesheet; DOM собирается `createElement`/`setAttribute`/`textContent`, HTML не вставляется.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. В `web-sys` включены `AnalyserNode`, `MediaStreamAudioSourceNode`, `MediaStreamAudioSourceOptions`; внешних зависимостей не добавлено.
- Generated: i18n не менялся (219 × 3); контрактные схемы/fixtures/TS-артефакты не менялись. Публичные HTTP-контракты `flora-api`, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. `/flora-fscp-e2e` применён.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --tests -- -D warnings` | ok |
| `cargo test --workspace` | **2677 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **68** (+2: level/peak parity, scrolling window/boost) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server -p social-messaging-server` | 102 |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 896 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node --test tools/*.test.mjs` | 178/178 |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| Chat artifact | `13e07b8e50e9eef6` 1 766 047 B raw / **565 677 B gzip** (`chat` ≤1.3 MB) |
| `node tools/p6_2/bridge_e2e.mjs --scenarios voice,photo,collage,video,video-transcode` | **15 результатов = 5 × 3**: 12 ran зелёные, WebKit `voice`/`video`/`video-transcode` skipped; `voice` — 48 баров, классы `0..=11`, живой уровень >0 в Chromium/Firefox, метр скрыт после send и cancel, axe 0, console — только ожидаемые 404 |
| `node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe` | AX 30/30 × 3, axe 0 |
| `node tools/p5_3/hydration_e2e.mjs --g2-smoke` | 3/3 движка; G2 reflow/reduced-motion/focus/axe/xss green |

### Residual (P6-2 не закрыт)

- Stickers (нет wire-kind: frozen v1 hardening сводит `sticker` к `unknown`; нужен product/wire-решение), collage сверх 4, voice/video-коллажи с фото, media hardening/signed URL и DOM-to-image share export — P6-4; FRC-V/FRC-I decode в web shell (native-only codecs; parity — P7-4); HE-AAC transcode; групповой голос/фото/видео; WebKit recording/video E2E.
- key-backup upload (heal) с паролем (blocked: нужен proven-password seam, bootstrap cut), bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**

## Slice P6-2s — chat media hardening (2026-11-26)

- **Вход:** HEAD `8ace83b` (`p6-2r`), дерево чистое. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; stickers/share export, bootstrap/approve/wipe, key-backup upload и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2s | chat media hardening | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; stickers, media-origin signed URL, share export, bootstrap/approve/wipe, provisioning — residual) | гейты ниже | per-kind MIME allow-list; hardened blob headers; media E2E results now gate the run; 6 unit tests; E2E 45/48 green`

### Что сделано

| Часть | Изменение |
| --- | --- |
| MIME policy | `flora-messaging::infrastructure::assets` получил `AssetMediaKind` и `normalize_media_content_type`: регистр и параметры нормализуются, allow-list — по виду ассета (image: jpeg/png/webp/avif/gif/`x-flora-frc-i`; voice: webm/ogg/mp4/aac/mpeg/wav/3gpp/amr; video: webm/mp4/quicktime/3gpp). Чужой вид, отсутствующий или >128-символьный тип деградирует в `application/octet-stream`; значение больше не эхоится произвольно. |
| Native parity | В allow-list сохранены `image/x-flora-frc-i` (mobile FRC-I) и HE-AAC `audio/mp4`, поэтому native-загрузки и legacy web не меняют поведение. |
| Blob headers | `http::assets` на GET-ответах отдаёт `Content-Disposition: attachment`, `Content-Security-Policy: sandbox; frame-ancestors 'none'`, `Referrer-Policy: no-referrer` поверх прежних `application/octet-stream`, `nosniff`, `private, no-store, max-age=0`; `X-Flora-*-Content-Type` несёт только allow-listed контейнер. |
| E2E harness | `bridge_e2e_stub.mjs` зеркалит новые заголовки; media-сценарии (`notify`/`voice`/`photo`/`collage`/`video`/`video-transcode`) теперь возвращают `status: "ran"`, поэтому их `passed` реально гейтит отчёт, а лейбл слайса — `P6-2s-chat-media-hardening`. |

### Архитектурное решение

- **Allow-list — единственный контроль метаданных ассета.** Сервер хранит и возвращает внутренний контейнер E2E-payload'а, но не расшифровывает его; поэтому политика применяется к декларируемому типу: активные (`text/html`, `image/svg+xml`) и чужие виду типы не пересекают границу. Деградация в `application/octet-stream` вместо `4xx` выбрана ради старых native-клиентов: неизвестный контейнер не ломает загрузку, но и не попадает в заголовки.
- **Заголовки повторяют media byte-route.** `products/flora_social/src/media.rs` уже отдаёт attachment/`sandbox; frame-ancestors 'none'`/`no-referrer` для `msg_`-медиа; тот же policy применён к session/bridge-пути `/api/messaging/{image,voice,video}-assets`. Payload остаётся `application/octet-stream`, shell его не рендерит напрямую, а расшифровывает fetch'ем; клиент читает контейнер из wire-блока, а не из ответа, поэтому клиентских правок нет.
- **Signed URL не вводится.** Chat-медиа — ciphertext за bridge; signed URL относится к media-origin для plaintext-медиа (`W7a3`/P6-4) и здесь дал бы bearer-ссылку на зашифрованный блоб без выгоды для расшифровки. Это записанный residual, а не забытая часть слайса.
- **Честный E2E-гейт.** Media-сценарии раньше возвращали результат без `status`, и `report.passed` их игнорировал; теперь успешный media-прогон помечен `ran`, и падение любого проверяемого media-кейса валит `bridge_e2e`.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Публичные HTTP-контракты `flora-api` (формы DTO), схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; i18n/контрактные артефакты не менялись.
- `/flora-fscp-e2e` применён: менялись только метаданные и заголовки opaque-ассетов, не конверт, не эпохи, не ключи.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2683 passed, 0 failed, 7 ignored** (+6) |
| `cargo test -p flora-messaging --lib` | **84** (+6: allow-list/параметры/fallback, чужой вид, oversized, attachment/sandbox-заголовки, voice-заголовки, невалидный контейнер не эхоится) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | 68 (без изменений) |
| contracts `check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 895 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 134 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` / `npm run lint` | ok / 0 errors (30 pre-existing mobile warnings) |
| `node tools/p6_2/bridge_e2e.mjs` | **48 результатов: 45 ran зелёные, 3 WebKit skipped** (`voice`/`video`/`video-transcode` — нет fake capture/MediaRecorder); media-сценарии 18 = 6 × 3: 15 ran зелёные (`notify`/`voice`/`photo`/`collage`/`video`/`video-transcode` в Chromium/Firefox; `photo`/`collage`/`notify` в WebKit); axe 0; console — только ожидаемые 404; chat artifact не менялся (`13e07b8e50e9eef6`, 565 677 B gzip) |

### Residual (P6-2 не закрыт)

- Stickers (нет wire-kind: frozen v1 hardening сводит `sticker` к `unknown`; нужен product/wire-решение), collage сверх 4, voice/video-коллажи с фото, DOM-to-image share export и media-origin signed URL для plaintext-медиа — P6-4; FRC-V/FRC-I decode в web shell (native-only codecs; parity — P7-4); HE-AAC transcode; групповой голос/фото/видео; WebKit recording/video E2E.
- key-backup upload (heal) с паролем (blocked: нужен proven-password seam, bootstrap cut), bootstrap/approve/wipe, organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**

## Slice P6-2t — device enrollment kernel (bootstrap slice 1) (2026-11-26)

- **Вход:** HEAD `8ace83b` (`p6-2r`), поверх незакоммиченной волны `p6-2s`. Production cutover/G2/P4/P5 exit не объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; UI approve, bootstrap target-side, key-backup heal и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2t | device enrollment kernel | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; approve UI, device-registry/epoch-identity migration, target D2D/unlock-complete, key-backup heal, wipe — residual) | гейты ниже | decisions recorded; FscpDeviceApi pending/list/approve; canonical Ed25519 approve; bridge adapter + UUID guards; 11 new tests`

### Решения (зафиксированы)

- [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-1 — stickers:** новый `sticker` kind запрещён frozen v1 (hardening → `unknown`), зарезервированный MIME отклонён; принят вариант «image-блок с прозрачным `image/webp` (fallback `image/png`) + клиентская подача», а до каталога — emoji/text. Wire/серверный allow-list/контракты не меняются.
- [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-2 — bootstrap scope:** клиентской оркестрации approve/pending нет нигде (legacy TS содержит только API-обёртки); shell-устройство не в `user_device_keys`; `key_epoch_public_identities` создаётся только `POST epochs`/`PUT key-backup` с companion keys; `NoBackup` не даёт epoch id. Поэтому bootstrap разложен на P6-2t (ядро), P6-2u (реестр/эпоха + approve UI), P6-2v (target D2D/unlock-complete/wipe).

### Что сделано

| Часть | Изменение |
| --- | --- |
| Kernel | `flora-client-fscp::devices`: `FscpDeviceApi` (pending/list/approve), `FscpDeviceEntry`/`FscpDeviceStatus` со строгим разбором, `register_pending_device` (public-ключи из собственных `FscpLocalMaterial`), `approve_pending_device` (Ed25519 над canonical `flora.messaging.device-approve.v1 | userUuid | keyEpochId | newDeviceUuid | approvingDeviceUuid`, trim/lowercase UUID, `NotRegistered` без server id). |
| Crate surface | `flora-client-web::fscp_profile` реэкспортирует новые типы/функции (single crate surface rule); новых зависимостей нет. |
| Bridge adapter | `BridgeE2eApi` реализует `FscpDeviceApi` по путям `/api/messaging/e2e/epochs/{epoch}/devices[/pending|/{device}/approve]`; non-UUID epoch/device → `TransportError::Protocol` до сети. |
| Tests | 4 unit (статусы, строгий parser, pending payload = local public halves, canonical trim/lowercase) + 5 integration (pending payload, approve-подпись проверяется `verify_detached` по canonical, unregistered fail-closed без вызова API, list/status/parser, transport propagation) + 2 wasm adapter (epoch-scoped URL, non-UUID guard). |

### Архитектурное решение

- **Отдельный порт, не расширение `E2eApi`.** `E2eApi` реализуют web-адаптер и пять test-fake'ов; добавление туда device-методов заставило бы править всех ради concern'а, который им не нужен. `FscpDeviceApi` — самостоятельный seam, реализуемый только теми хостами, которые включают enrollment.
- **Подпись — единственный источник доверия.** Approve строится из stored device signing key и canonical-строки сервера; UUID нормализуются (trim/lowercase), чтобы UI с uppercase-ID не дал неверифицируемую подпись. JWT сам по себе устройство trusted не делает.
- **Fail closed без server device id.** Устройство без `deviceUuidFromServer` не может approve: клиент не изобретает id и не пытается подписать «как будто» — возвращает `NotRegistered` и не ходит в сеть.
- **Без UI в этом срезе.** Approve на незарегистрированном устройстве сервер отклонит; автопубликация нового ключа до approve сломала бы расшифровку у старого устройства; `NoBackup` не даёт epoch id. Кнопка без этих предусловий была бы нерабочей/небезопасной, поэтому срез — ядро и транспорт, а следующий начинается с миграции реестра/эпохи.
- **Forward compatibility.** Неизвестный `status` устройства сохраняется строкой (`Unknown`), а не отбрасывается и не маппится в Active/Pending — будущий серверный статус не превратится в доверенное устройство.

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14. Публичные HTTP-контракты `flora-api`, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; i18n/контрактные артефакты не менялись.
- `/flora-fscp-e2e` применён: менялся только клиентский orchestration-слой, не конверт, не эпохи, не backup и не ключи.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2692 passed, 0 failed, 7 ignored** (+9) |
| `cargo test -p flora-client-fscp --lib` | **4** |
| `cargo test -p flora-client-fscp --test devices` | **5** |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **70** (+2) |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node tools/check_path_names.mjs` | 2 898 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| Browser E2E | `bridge_e2e` **48 результатов: 45 ran зелёные, 3 WebKit skipped** (`voice`/`video`/`video-transcode`), лейбл `P6-2t-device-enrollment-kernel`; прежние сценарии без регрессий; chat artifact `1814f688ed042eb9` 1 766 047 B raw / **579 693 B gzip** (`chat` ≤1.3 MB) |

### Residual (P6-2 не закрыт)

- **P6-2u:** device-registry/epoch-identity prerequisite (heal/`PUT key-backup` с `epochIdentityPublicKeys` или `POST epochs`) и approve-UI на уже зарегистрированном устройстве; миграция легаси-устройства в `user_device_keys`.
- **P6-2v:** target-side `GET recover-key`, открытие `DeviceToDeviceRecoveryEnvelope`, восстановление primary-epoch материала в `FscpLocalMaterial`, `unlock-complete` в FSM `recovering`, wipe старых ключей.
- key-backup heal с паролем (blocked на proven-password seam: `ensure_key_backup_on_server` пишет только `missing`/`unreadable` при `authoritative_overwrite`, healthy backup → `unchanged`); stickers — каталог/UI по D-P6-2-1; collage сверх 4, voice/video-коллажи, DOM-to-image share export и media-origin signed URL — P6-4; FRC-V/FRC-I decode — P7-4; групповой голос/фото/видео; WebKit recording/video E2E; organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual. **P6-2 не закрыт; production chat cut не объявлен; изменения волн P6-2s/P6-2t не закоммичены.**

## Slice P6-2u — device registry migration + approve UI (2026-11-26)

- **Вход:** HEAD `0ad5e27` (`p6-2t`), дерево чистое. Production cutover/G2/P4/P5 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; UI approve поверх
  уже зарегистрированного устройства, key-backup heal, D2D target-side и provisioning не
  появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2u | legacy device migration + approve UI | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; target D2D/unlock-complete, key-backup heal, per-device shell keys, stickers/collages, provisioning — residual) | гейты ниже | static migrate-legacy route; legacy-binding preconditions; kernel ensure_registered_device; devices panel; E2E devices 3/3`

### Решения (зафиксированы)

- [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-3 — legacy device migration:** dedicated
  `POST .../devices/migrate-legacy` переносит существующую `user_e2e_keys`-привязку в
  `user_device_keys` как genesis-устройство epoch. Условия: FSM
  `active`/`active_new_epoch`/`recovering`/`not_initialized`; непустой legacy `deviceUuid`;
  agreement-ключ совпадает с сохранённым; epoch не имеет ни одной строки устройства. Approve-
  подпись не запрашивается (это миграция, не enrollment); последующие устройства — `pending` +
  подпись active-устройства. `PUT key-backup`+backfill и `POST epochs` отклонены (backup-
  зависимость / destructive locked-only).
- [`../security/e2e_security.md`](../security/e2e_security.md) §Devices — **errata-7**: контракт
  тела, коды, идемпотентность, `KeyEpochPublicIdentity` из `signingPublicKeyBase64Url`, 409
  после появления любой строки epoch.

### Что сделано

| Часть | Изменение |
| --- | --- |
| Contracts | `MigrateLegacyDeviceRequestDto` / `MigrateLegacyDeviceResponseDto` в `flora-messaging-contracts`; ручного mirror в TS нет (E2E-контракт shell↔API остаётся `Value` в клиентском ядре). |
| Server repo | `migrate_legacy_device`: bootstrap-epoch guard, advisory lock на `(user, epoch)`, FSM-гейт (frozen/locked отказ), чтение `user_e2e_keys`, нормализация std/url-safe 32-byte ключей, проверка пустого реестра, `ensure_epoch_identity_tx`, вставка `Active`-строки с legacy `deviceUuid`, идемпотентный повтор/Pending→Active, `Revoked`→409. Добавлен `E2eEpochRepoError::InvalidRequest`. |
| Server HTTP | Route `POST /api/messaging/e2e/epochs/{key_epoch_id}/devices/migrate-legacy`; 400/403/409/500 mapping; `MigrateLegacyDeviceError` в application. |
| Kernel | `FscpDeviceApi::migrate_legacy_device`; `FscpEnrollmentState` (`Active`/`Pending`/`Revoked`/`Unknown`/`Foreign`); `FscpDeviceEnrollment`; `ensure_registered_device` (list → migrate only on an empty epoch → re-list and match by signing+agreement keys; foreign epoch never overwritten); `list_devices` отклоняет строки чужой epoch; `BOOTSTRAP_KEY_EPOCH_ID` реэкспортирован. |
| Bridge | `BridgeE2eApi::migrate_legacy_device` по epoch-scoped пути; non-UUID epoch отклоняется до сети. |
| Shell | `chat_devices` panel: state machine (off/enrolling/active/pending-self/revoked/foreign/unavailable), generation guard, refresh, approve (short-lived material duplicate), list rendered with `createElement`/`textContent`; panel clears on idle/shell lock; `ChatLabels` + `config_attr` расширены. |
| View | `flora-chat-devices` section с `aria-labelledby`, `role=status`, `role=alert`, refresh-кнопкой; `data-flora-devices` phase; 14 i18n-ключей × 3 locale (233 keys). |
| CSS | `.flora-chat__devices*` — inline flow, без absolute/новых grid-координат. |
| E2E | Stub: in-memory device registry (`migrate-legacy`, `pending`, `approve`, list), `seedPendingDevice`; сценарий `devices`: unlock → миграция → текущее active-устройство → seeded pending → approve. |

### Архитектурное решение

- **Миграция, а не enrollment.** Genesis-строка берётся из уже существующей legacy-привязки
  `(deviceUuid, agreementKey)`; новый `deviceUuid` не выдаётся, agree-подпись не подделывается.
  Реестр пуст только у epoch, где ещё нет ни одного trusted-устройства, поэтому «вторым»
  устройством этот путь не пользуется.
- **Один источник ключей.** Pending/migrate payload собирается из тех же `FscpLocalMaterial`,
  что подписывают сообщения; approve-подпись — Ed25519 над серверной canonical-строкой.
- **Fail closed.** `NotRegistered` без server device id, `Protocol` при чужой epoch/невидимой
  строке после миграции, `Foreign` вместо перезаписи чужого устройства; unknown status остаётся
  строкой, а не превращается в `Active`.
- **UI без second cache.** Панель не хранит ключи и bridge token: token читается из live-сессии
  на каждый запрос, material дублируется только на время approve; при lock/idle панель
  очищается и скрывается, late response отсекается generation-счётчиком.
- **Общий legacy device id.** Все браузеры аккаунта разделяют legacy `deviceUuid` — это
  соответствует legacy-модели «одно устройство на аккаунт»; per-device ключи shell — отдельный
  срез (D-P6-2-3).

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14.
- Публичный HTTP-контракт `flora-api` расширен одним маршрутом и двумя DTO; схема БД, FSCP
  wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/
  `apps/web/lib/fscp` не тронуты.
- `/flora-fscp-e2e` применён: менялся server-side реестр устройств и клиентская оркестрация, не
  конверт, не эпохи, не backup и не ключи; D2D/unlock-complete не включались.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2703 passed, 0 failed, 7 ignored** (+11) |
| `cargo test -p flora-client-fscp --lib` | **4** |
| `cargo test -p flora-client-fscp --test devices` | **11** (+6: empty epoch migrates, active reused, pending self, foreign epoch, cross-epoch row, invisible row) |
| `cargo test -p flora-messaging --lib` | **86** (+2: key normalization, invalid keys) |
| `cargo test -p flora-messaging --test device_registry_pg` | 3 gated PG-теста добавлены (migrate + idempotent replay, foreign/malformed/FSM, `NotInitialized` genesis); без `FLORA_DEVICE_PG=1` — no-op; в этом окружении PG недоступен (`connect: PoolTimedOut`), прогон не получен |
| `cargo test -p flora-tokens --test parity` | 6 (233 keys × 3 locale) |
| `cargo test -p social-web-view --features messaging,leptos-ssr` | 45 |
| `cargo test -p social-web-server -p social-messaging-server` | 62 + 6 |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **70** |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 900 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — known mobile RN-entry residual (`react-native/index.js` Flow `typeof` parse), unchanged |
| Browser E2E | `bridge_e2e` **51 результатов: 48 ran зелёные, 3 WebKit skipped** (`voice`/`video`/`video-transcode`), лейбл `P6-2u-device-registry-approve-ui`; `devices` 3/3: chromium/firefox/webkit — миграция, одна active-строка с current-маркером, seeded pending → `Approve` → `Active`, invite-запрос `/approve` записан, axe 0; прежние сценарии без регрессий; chat artifact `488cce15c51d4401` 1 809 153 B raw / **577 728 B gzip** (`chat` ≤1.3 MB) |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0 |
| Hydration | `hydration_e2e --g2-smoke` 3/3 движка, green |

### Residual (P6-2 не закрыт)

- **P6-2v:** target-side `GET recover-key`, открытие `DeviceToDeviceRecoveryEnvelope`,
  восстановление primary-epoch материала в `FscpLocalMaterial`, `unlock-complete` в FSM
  `recovering`, wipe старых ключей.
- Per-device ключи shell (сейчас все браузеры делят legacy `deviceUuid`); key-backup heal с
  паролем (blocked на proven-password seam); approve-токен не используется до P6-2v;
  genesis-миграция наследует JWT-доверие legacy `user_e2e_keys` (украденный JWT может заменить
  legacy-ключ и занять genesis до первого unlock; ciphertext при этом не раскрывается) — на
  security sign-off, закрывается password-proof seam-ом вместе с heal.
- Stickers — каталог/UI по D-P6-2-1; collage сверх 4, voice/video-коллажи, DOM-to-image share
  export и media-origin signed URL — P6-4; FRC-V/FRC-I decode — P7-4; групповой голос/фото/видео;
  WebKit recording/video E2E; organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA,
  security sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` —
  pilot-фикстура; host-only `flora-client-web` nonce-test residual.
- **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**


## Wave P6-2v — device recovery kernel (target + source), 2026-11-26

**Entry:** `ea06d6d` (`p6-2u`), clean tree. Model: `opencode/go/deepseek-v4.1-flash` (in-thread).

### What changed

- `products/flora_client/crates/flora_client_fscp/src/recovery.rs` — new I/O-free module:
  `FscpRecoveryApi` port (GET/POST `recover-key`, `unlock-complete/challenge`, `unlock-complete`),
  strict parsers of both server bodies, `open_recovered_material` (registry-attested source key,
  D2D open, epoch decode, primary material), `build_unlock_complete_canonical`,
  `recovery_payload_from_local_material`, `build_unlock_complete_payload` (recovered-status
  password backup + per-epoch Ed25519 signatures + device keys), `deliver_recovery_envelope`
  (source) and `complete_unlock_recovery` (target orchestration + registry rebind).
- `src/sync.rs` — `uuid_v4_from_rng` and revision readers shared with recovery
  (`read_backup_revision` / `read_epoch_set_revision`), no behaviour change.
- `src/lib.rs`, `flora_client_web/src/lib.rs` — surface re-exports (single-crate surface rule).
- `apps/social_web/wasm_entry/src/chat_api.rs` — `BridgeE2eApi` implements `FscpRecoveryApi`;
  recovery paths are epoch/device-scoped with UUID guards; two host tests.
- `tests/recovery.rs` — 12 integration tests against `fscp-d2d-recovery-v1.json` and a
  three-port fake.
- `tools/p6_2/bridge_e2e.mjs` — slice label only (`P6-2v-device-recovery-kernel`).
- `documents/plan/p6_2_decisions.md` — D-P6-2-4; plan log entry added.

### Boundaries

- No new crates (76), `tools/architecture.toml` untouched, validator 76/14.
- No generated artifacts changed (schemas/i18n/TS copies untouched).
- Public HTTP contracts (DTO shapes), DB schema, FSCP wire, epochs, backup and vectors unchanged;
  `products/fscp/ts` and `apps/web/lib/fscp` untouched.
- `/flora-fscp-e2e` applied: recovery composes the frozen build/open and canonical lines; no
  envelope field, epoch rule, franking, group or backup format changed.
- Kernel owns no storage: the host overwrites the profile with the returned material (wipe of
  the pre-recovery identity); `KeyStorage` stays out of the recovery ports.

### Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2717 passed, 0 failed, 7 ignored** (+14) |
| `cargo test -p flora-client-fscp --test recovery` | **12** (golden-vector open, registry statuses, substituted response, canonical/signatures/recovered commitment, blank password/malformed device key, full target sequence, source round-trip, revoked target, malformed registry key, pending source) |
| `cargo test -p flora-client-fscp --lib` | **6** (+2: canonical ordering, target-status predicate) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **72** (+2) |
| `cargo test -p flora-client-web` | 0 (surface-only crate) |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 902 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — known mobile RN-entry residual (Flow `typeof` parse in `react-native/index.js`), unchanged |
| Chat artifact | `9636356feacff7f6` 1 808 418 B raw / **577 742 B gzip** (`chat` ≤1.3 MB) |
| Browser E2E | `bridge_e2e` per engine, label `P6-2v-device-recovery-kernel`: chromium **17/17**, firefox **17/17**, webkit **14 ran + 3 skipped** (`voice`/`video`/`video-transcode`); the single 3-engine invocation in one process reproducibly stalls at 30 s unlock wait in `collage` (harness resource limit; the same scenario alone and both engine pairs pass) |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0 |
| Hydration | `hydration_e2e --g2-smoke` 3/3 engines, green |

### Residual (P6-2 not closed)

- Approve/recovery UI on both devices (notification, fingerprint, confirm the request, confirm the
  envelope delivery) and wiring recovery into the shell resolve/unlock: product slice.
- Per-device shell keys (all browsers still share the legacy `deviceUuid`); key-backup heal with
  password (blocked on the proven-password seam); `unlock-complete` rejects a commitment that did
  not change, so a repeated recovery of the already-`recovered` epoch set must go through a product
  decision (new epoch or server errata), not a silent rewrite.
- Stickers per D-P6-2-1; collage over 4, voice/video collages, DOM-to-image share export,
  media-origin signed URL — P6-4; FRC-V/FRC-I decode — P7-4; group voice/photo/video; WebKit
  recording/video E2E; organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security
  sign-off, 30-day canary, G2/perf chat pages; `MeResponse` in `/profile` — pilot fixture;
  host-only `flora-client-web` nonce-test residual.
- **P6-2 not closed; production chat cut not declared; wave changes not committed.**

## Wave P6-2w — trusted-device recovery source UX, 2026-11-26

**Entry:** `036b7b4` (`p6-2v`), clean tree. Model: `opencode/go/deepseek-v4.1-flash` (in-thread).

### What changed

- `apps/social_web/wasm_entry/src/chat_devices.rs` — every registry row shows the signing-key
  fingerprint (`device_fingerprint`); `Approve` and `Send recovery key` open a confirmation step
  bound to that fingerprint (or the target name), `Cancel` returns to the row; a successful approve
  opens the recovery confirmation for the same row; the recovery action composes
  `recovery_payload_from_local_material` + `deliver_recovery_envelope` with the source signing key
  and the server device id, and is restricted to bootstrap-epoch rows; success shows the local
  expiry time, failure a typed recovery line; lock/idle reset both confirmations and the in-flight
  marker.
- `apps/social_web/wasm_entry/src/chat.rs` — host-testable `device_fingerprint` (first twelve
  base64url characters in groups of four, `…` when truncated, `—` when the key carries no usable
  characters) with a unit test.
- `apps/social_web/wasm_entry/src/web_chat.rs` — `format_time` shared with the panel (visibility
  only, no behaviour change).
- `apps/social_web/view/src/messaging.rs` — eight `data-flora-label-devices-*` attributes
  (`fingerprint`, `confirm_approve`, `cancel`, `recovery`, `recovery_sending`,
  `recovery_confirm`, `recovery_sent`, `recovery_error`), content fields, resolver entries and
  SSR-contract assertions.
- `i18n/{en,ru,ar}/common.json` — eight chat device keys (241 keys per locale);
  `libs/flora_tokens/generated/i18n_keys.rs` regenerated; `libs/flora_tokens/tests/parity.rs`
  key list extended to 241.
- `tools/p6_2/bridge_e2e_stub.mjs` — `POST`/`GET .../devices/{uuid}/recover-key`: stores the
  posted envelope, echoes its `recoveryRequestId`, returns a 15-minute expiry; state reset clears
  the envelopes.
- `tools/p6_2/bridge_e2e.mjs` — `devices` scenario now checks the fingerprint, the cancel path,
  the approve confirmation, the approve request, the recovery confirmation, the `recover-key`
  request and the stored envelope.

### Boundaries

- No new crates (76), `tools/architecture.toml` untouched, validator 76/14.
- No generated contract artifacts changed; no HTTP contract, DB schema, FSCP wire, epoch, backup,
  franking or group change; `products/fscp/ts` and `apps/web/lib/fscp` untouched.
- `/flora-fscp-e2e` applied: recovery composes the already-frozen D2D build/open and canonical
  lines; the envelope is encrypted to the registry-attested target agreement key and signed with
  this device's stored signing key.
- i18n: 241 keys × 3 locales, parity regenerated and asserted.

### Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2717 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **73** (+1 fingerprint) |
| `cargo test -p social-web-view --lib --all-features` | 45 |
| `cargo test -p flora-tokens --test parity` | 6 (241 keys × 3 locales) |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 902 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — known mobile RN-entry residual, unchanged |
| Chat artifact | `47ef71f850c69a9a` 1 853 780 B wasm / **609 769 B gzip** (route group 624 061 B gzip; `chat` ≤1.3 MB) |
| Browser E2E | per-engine full runs: chromium **17/17**, firefox **17/17**, webkit **14 ran + 3 skipped** (`voice`/`video`/`video-transcode`); `devices` covers fingerprint, cancel, approve-confirm, recovery-confirm, `recover-key` request and stored envelope, axe 0; after the final confirm-text change `devices` re-ran **3/3 engines** on `47ef71f850c69a9a` |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0 |
| Hydration | `hydration_e2e --g2-smoke` 3/3 engines, green |

### Residual (P6-2 not closed)

- **P6-2x** — target side: per-device shell keys, pending registration of a material-less browser
  from the backup's `primaryKeyEpochId`, `complete_unlock_recovery` with registry rebind, and the
  target approve/recovery UI (notification, waiting, fingerprint, password).
- Key-backup heal with a password (proven-password seam); repeated recovery of an
  already-`recovered` epoch set (commitment `409`) needs a product decision or a new epoch.
- Stickers per D-P6-2-1; collage over 4, voice/video collages, DOM-to-image share export,
  media-origin signed URL — P6-4; FRC-V/FRC-I decode — P7-4; group voice/photo/video; WebKit
  recording/video E2E; organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security
  sign-off, 30-day canary, G2/perf chat pages; `MeResponse` in `/profile` — pilot fixture;
  host-only `flora-client-web` nonce-test residual.
- **P6-2 not closed; production chat cut not declared; wave changes not committed.**

## Slice P6-2x — target-side device identity + approval token relay (2026-11-26)

- **Вход:** HEAD `9a99881` (`p6-2w`), дерево чистое. Production cutover/G2/P4/P5 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; target UI, push,
  heal и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2x | target-side device identity + approval relay | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; target UI/push, legacy→per-device conversion, heal — residual) | гейты ниже | pending profile marker; device halves in profile; begin/complete/adopt enrollment; token relay через recover-key; errata-8`

### Решения (зафиксированы)

- [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-6 — target-side device identity:** браузер без
  материала создаёт собственную device-пару и регистрирует её `pending` в epoch из
  `primaryKeyEpochId` backup-метаданных; профиль помечается `pendingDeviceEpoch` и resolve
  отвечает `registration_pending`, не сверяя идентичность с `user_e2e_keys`. Device-половины
  (`deviceAgreementPrivateB64`/`deviceSigningPrivateB64`) живут рядом с epoch-половинами и
  используются реестром/approve/подписью source-конверта; legacy-профили падают обратно на
  epoch-половины. `complete_pending_recovery` завершает `unlock-complete`, `adopt_recovered_material`
  собирает итоговый профиль.
- **Errata-8** в [`e2e_security.md`](../security/e2e_security.md): approval-токен доставляется
  target-у через `POST/GET recover-key` (binding проверяется сервером), а `unlock-complete`
  связывает токен с `keyBackup.primaryKeyEpochId` и ключами строки `newDeviceUuid`.

### Что сделано

| Часть | Изменение |
| --- | --- |
| Kernel модель | `fscp_client::FscpDeviceKeys` (agreement+signing, `Zeroizing`, redacted `Debug`); `FscpLocalMaterial` получил `device_keys` и `pending_device_epoch`; аксессоры `device_*` с legacy-fallback; `with_device_uuid_from_server` сохраняет идентичность при пересборках publish/sync/finalize. |
| Profile codec | `FscpProfileRecord` — необязательные `deviceAgreementPrivateB64`, `deviceSigningPrivateB64`, `pendingDeviceEpoch` (`skip_serializing_if`, старые записи парсятся без изменений); частичная device-пара и не-UUID epoch отклоняются типизированно (`PartialDeviceKeys`, `InvalidPendingDeviceEpoch`). |
| Device registry | `pending_payload`/`signing_public_key_base64url`/`ensure_registered_device`/`approve_pending_device` используют device-половины (legacy — epoch); новый `keys::device_agreement_public_key_base64_url`; unit-тест на публикацию device-ключей. |
| Target enrollment | `recovery::primary_key_epoch_id_from_backup`, `create_pending_device_material`, `begin_pending_enrollment`, `pending_enrollment_state`, `complete_pending_recovery`, `adopt_recovered_material`; `FscpPendingEnrollment`. |
| Resolve/sync | Pending-профиль короткозамыкает resolve (`registration_pending`, без серверных чтений и перезаписи) и не ретраится в `sync_fscp_on_login`; `duplicate_material` сохраняет device-ключи/маркер. |
| Relay | `DeliverRecoveryParams.trusted_device_approval_token` → тело `POST recover-key`; `FscpRecoveryEnvelopeResponse.trusted_device_approval_token`; `complete_unlock_recovery` берёт relayed-токен при `proof: None` (иначе `MissingProof`). |
| Server | DTO `PostDeviceRecoveryEnvelopeRequestDto.trustedDeviceApprovalToken` + optional поле в GET-ответе; `E2eProofTokens::{DeviceApprovalClaims, verify_device_approval_claims}`; POST проверяет kind/user/TTL/epoch/target и хранит токен с конвертом; GET возвращает; `unlock-complete` сверяет epoch и ключи pending-строки. Миграция `20261126120000_device_recovery_approval_token.sql` (nullable column + length check). |
| Shell | `chat_devices` хранит approval-токен после approve и передаёт его с конвертом; материал панели/дубликаты сохраняют device-ключи; E2E stub хранит/возвращает токен. Target UI сознательно не добавлен — см. residual. |
| Tests | +15: 5 codec/identity, 1 device payload, 6 recovery (metadata/pending/state/no-proof/relay/adopt), 1 resolve short-circuit, 1 token claims, 1 PG-gated relay test. |

### Архитектурное решение

- **Pending-профиль — не epoch-материал.** Флаг живёт в профиле, а не в отдельном state kind:
  новых `fscp.*` видов и миграций не появляется, а resolve отличает идентичность от материала
  до любых серверных чтений. Legacy-профили остаются валидными, поэтому конверсия существующих
  браузеров — не prerequisite этого среза.
- **Device-ключи — дополнение, а не замена.** Сообщения и password backup остаются на epoch-
  половинах; меняется только источник ключей реестра/approve/D2D. Это сохраняет wire/backup и
  позволяет одному коду обслуживать оба поколения профилей.
- **Relay вместо второго канала.** Токен едет вместе с уже существующим конвертом: POST проверяет
  binding до записи, GET отдаёт его target-у, `unlock-complete` дополнительно привязывает к
  epoch и ключам. Повторная отправка конверта без токена остаётся легальной (recovery-phrase flow).

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14.
- Публичный HTTP-контракт расширен аддитивно (optional token в request/response
  `flora-messaging-contracts`); БД — одна nullable-колонка миграцией. FSCP wire/эпохи/backup/
  franking/группы и векторы не менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты;
  i18n не менялся. `/flora-fscp-e2e` применён.

### Гейты

- `cargo fmt --all --check`; clippy workspace `-D warnings`; clippy
  `social-web-wasm-entry --features chat --target wasm32-unknown-unknown` `-D warnings`.
- `cargo test --workspace` — **2732 passed, 0 failed, 7 ignored** (+15);
  `fscp-client --lib` **351** (+5); `flora-client-fscp --lib` **7** (+1);
  `flora-client-fscp --test recovery` **18** (+6); `--test resolve` **19** (+1);
  `--test devices` 11; `flora-messaging --lib` **87** (+1); PG-gated
  `device_registry_pg` **4** (relay test added; без `FLORA_DEVICE_PG=1` — no-op, локальный PG
  недоступен); `flora-tokens --test parity` 6 (241 × 3).
- Contracts `check` / `generate --check` 18; `check_path_names` 2 903/0; `doc-lint` 135/0;
  `check_fscp_purity` 0 violations; `check_client_web_features` map exact (`fscp` wasm 89);
  `node --test` 178/178; validator 76; architecture-docs 76+0/29; `cargo deny` ok; typecheck ok;
  lint 0 errors (30 pre-existing mobile warnings); `npm test` 1 083/1 084 — тот же
  pre-existing mobile RN-entry residual.
- Chat artifact `0025365043230715` 1 856 535 B raw / **610 666 B gzip** (route-group total
  1 932 016 B raw / 625 360 B gzip; `chat` ≤1.3 MB).
- `bridge_e2e` — **51 результат = 17 сценариев × 3**: chromium **17/17**, firefox **17/17**,
  webkit **14 ran + 3 skipped** (`voice`/`video`/`video-transcode`); все checks зелёные;
  `devices` подтверждает approve → recovery-confirm → `POST recover-key` (теперь с relayed-
  токеном в теле). Полная матрица снята на артефакте `c838da925d9ac87a`; после правки выбора
  токена (только `chat_devices`) артефакт пересобран (`0025365043230715`) и сценарий `devices`
  перепрогнан на нём во всех трёх движках — **3/3 ran**. `ax_smoke --spawn-shell --session
  --axe` 30/30 × 3, axe 0; `hydration_e2e --g2-smoke` green.

### Residual

- **P6-2y (target UI)** — ожидание approve (polling), fingerprint своего ключа, ввод пароля,
  `complete_pending_recovery` + persist/adopt в shell, разрешение `recovering`-состояния в
  unlock-панели; push-уведомление на старое устройство; конвертация legacy-профилей на
  per-device ключи (сейчас новый браузер получает идентичность только через pending-enrollment,
  существующие делят legacy `deviceUuid`).
- Key-backup heal с паролем (proven-password seam); repeated recovery уже-`recovered` epoch set
  (`409` commitment) — продуктовое решение/new epoch; stickers по D-P6-2-1; collage сверх 4,
  voice/video-коллажи, DOM-to-image share export и media-origin signed URL — P6-4; FRC-V/FRC-I
  decode — P7-4; групповой голос/фото/видео; WebKit recording/video E2E; organizer cache cleanup,
  messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы;
  `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual.
  **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**

## Slice P6-2y — target-side trusted-device recovery UX (2026-11-26)

- **Вход:** HEAD `5591ef6` (`p6-2x`), дерево чистое. Production cutover/G2/P4/P5 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; push, heal,
  legacy→per-device conversion и provisioning не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2y | target-side recovery UX | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; push, legacy→per-device conversion, heal — residual) | гейты ниже | recovery-блок в unlock-панели; явный старт; polling 5 s + check; `recovery`-фаза; finish через password; `recovering`-FSM`

### Решение

Записано в [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-7**. Восстановление запускается
явным действием, а не авто-enrollment: unlock-панель в `needs-password`/`wrong-password` (и в
`recovering`-FSM, где форма пароля скрыта) показывает блок «Recover this browser» с объяснением.
Старт читает backup-метаданные, регистрирует pending-идентичность (`begin_pending_enrollment`) и
сразу пишет pending-профиль под cross-tab owner gate — повторный resolve возвращает
`registration_pending`, и панель возобновляет ожидание. Ожидание опрашивает реестр раз в 5 с
(один запрос в полёте) и даёт ручную проверку; `Active` открывает форму, submit которой идёт в
`complete_pending_recovery` → `adopt_recovered_material` → запись профиля → обычное открытие
сессии, `Revoked`/`Foreign` останавливает опрос и предлагает начать заново. Поздние ответы
отбрасываются generation-счётчиком, pending-материал удаляется на lock/logout/idle.

### Что сделано

| Часть | Изменение |
| --- | --- |
| Kernel | `device_signing_public_key_base64_url` — публичная signing-половина device-пары (реестр, approve и fingerprint панели); `pending_enrollment_state` переиспользует её вместо локальной копии. |
| Unlock-панель | `UNLOCK_PENDING`/`UNLOCK_RECOVERY`/`UNLOCK_RECOVERING`; `RegistrationPending` с pending-маркером больше не `Failed`; `recovering`-FSM показывает recovery-блок без формы; `needs-password`/`wrong-password` оставляют форму и добавляют блок. |
| Recovery-блок (SSR) | `#flora-chat-recovery` — status, `Recover this browser`, `Check approval`, error; `RECOVERY_LABELS_ID` — 17 новых `data-flora-label-*`; блок внутри `#flora-chat-unlock`, CSS `.flora-chat__recovery` на токенах. |
| Shell-адаптер | `chat_recovery`: старт/возобновление/опрос/завершение через `BridgeE2eApi`; HTTP только через bridge token; профиль пишется под `WebLocksExecutor`; fingerprint своего signing-ключа; submit формы перехватывается в `recovery`-фазе. |
| Ошибки | отдельные строки для пустого пароля, отсутствующего конверта (`404`) и непригодного конверта (`MissingProof` или провал проверки); прочее — общая «could not be finished». |
| i18n | 17 ключей `messaging.chat.recovery.*` × 3 locale (241 → 258); `flora-tokens-generate` перегенерировал `i18n_keys.rs`; parity-тест расширен (не ослаблен). |
| E2E | stub: режим `recover` (metadata `primaryKeyEpochId`, FSM `recovering`), `unlock-complete/challenge`, `unlock-complete` (проверка proof/epoch-set, promote pending → Active), `beginRecovery()`; сценарий `recovery` — два контекста (source + target), реальный D2D-конверт и `unlock-complete`, перезагрузка через второй page того же контекста. |

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14.
- Публичный HTTP-контракт, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не
  менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; `cargo deny` без новых
  зависимостей.
- `/flora-fscp-e2e` применён: recovery использует закреплённые build/open конверта, canonical
  `unlock-complete` и recovery-epoch status; wire не расширялся.
- `recovery_completion_failure`/`pending_enrollment_decision` — host-testable политика в
  `chat.rs`, DOM-адаптер в `chat_recovery` (wasm32).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2 733 passed, 0 failed, 7 ignored** (+1 kernel helper) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **75** (+2 recovery policy) |
| `cargo test -p flora-client-fscp --lib` | 8 (+1 device signing half) |
| `cargo test -p flora-client-fscp --test recovery` / `--test resolve` / `--test devices` | 18 / 19 / 11 |
| `cargo test -p social-web-view --lib --all-features` | 45 |
| `cargo test -p flora-tokens --test parity` | 6 (258 keys × 3 locales) |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 904 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — тот же pre-existing mobile RN-entry residual |
| Chat artifact | `682778998382900b` 2 003 740 B wasm / **637 424 B gzip** (route-group total 2 079 221 B raw / 652 200 B gzip; `chat` ≤1.3 MB) |
| Browser E2E | chromium full **18/18** и `restore`/`devices`/`recovery` × 3 движка на предыдущем артефакте `c1f3a71d7c57ea70`; после финального переноса waiting-строки в блок артефакт пересобран (`682778998382900b`) и `recovery` перепрогнан — **3/3 движка**; firefox full **18/18**, webkit full **15 ran + 3 skipped** (`voice`/`video`/`video-transcode`) на артефакте той же волны |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0; `bridge_e2e` axe: source и target frame 0 critical/serious |
| Hydration | `hydration_e2e --g2-smoke` 3/3 engines, green |

Сценарий `recovery` проверяет: `recovering`-состояние и видимый блок с подсказкой, отсутствие
публикации собственного ключа, старт → `pending-approval` с fingerprint и `Check approval`,
ровно один `POST .../devices/pending` и одну pending-строку после второго page, approve и
`POST recover-key` с relayed-токеном на source-устройстве, переход в `recovery`-фазу, метку
`Finish recovery`, `POST unlock-complete` с proof из конверта и одним recovered-эпохом, promote
строки в `Active`, «Это устройство» в панели и открытый composer.

### Residual

- **P6-2z (product)** — push-уведомление на старое устройство (нет push-инфраструктуры; отложено
  к P6-4/P7); конвертация legacy-профилей на per-device ключи (нужен self-approve-срез: создать
  device-пару, pending, подписать approve своим же active-ключом) — отдельное решение.
- Key-backup heal с паролем (proven-password seam); repeated recovery уже-`recovered` epoch set
  (`409` commitment) — продуктовое решение/new epoch; stickers по D-P6-2-1; collage сверх 4,
  voice/video-коллажи, DOM-to-image share export и media-origin signed URL — P6-4; FRC-V/FRC-I
  decode — P7-4; групповой голос/фото/видео; WebKit recording/video E2E; organizer cache cleanup,
  messaging DNS/TLS/provisioning, Redis HA, security sign-off, 30-day canary, G2/perf chat-страницы;
  `MeResponse` в `/profile` — pilot-фикстура; host-only `flora-client-web` nonce-test residual.
  **P6-2 не закрыт; production chat cut не объявлен; изменения волны не закоммичены.**

## Slice P6-2z — per-browser device identity (2026-11-26)

- **Вход:** HEAD `fd6a58c` (`p6-2y`), дерево чистое. Production cutover/G2/P4/P5 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire не менялись; push, heal,
  повторный recovery и revoke genesis-строки не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-2z | per-browser device identity | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; push, heal, repeated recovery, genesis revoke — residual) | гейты ниже | explicit conversion; epoch-key approve; finalize keeps own registry id; panel control; E2E 3 engines`

### Решение

Записано в [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-2-8**. Legacy-аккаунт имеет одну
привязку `user_e2e_keys`, и genesis-устройство переносится из неё, поэтому все браузеры до
конверсии предъявляют один `deviceUuid`. Панель устройств предлагает явное действие «Use a
separate key for this browser», пока открытый материал не несёт device-пары и его строка
`Active`: ядро генерирует свежую device-пару, регистрирует её `pending` и подтверждает
Ed25519-подписью epoch-ключа этого браузера над canonical `device-approve.v1`. Epoch-половины
остаются прежними, профиль получает device-половины и server-id новой строки. Отдельно
исправлен `finalize_with_server_pubkey`: bundle называет общую legacy-привязку, поэтому профиль с
device-парой сохраняет свой registry-id (иначе approve и D2D-подпись после перезагрузки уходили
в чужую строку).

### Что сделано

| Часть | Изменение |
| --- | --- |
| Kernel | `convert_legacy_device_identity` + `FscpDeviceConversion`; `generate_device_keys` из инжектированного `Rng`; `approve_with_device` с явным approver id; `FscpDeviceError::RandomSource`; `finalize_with_server_pubkey` сохраняет registry-id профиля с device-парой. |
| Panel (wasm) | `#flora-chat-devices-convert` + hint; конверсия под owner gate, запись профиля, замена открытого материала, notice и refresh; ошибка не меняет профиль; поздние ответы отбрасываются generation-счётчиком. |
| SSR | Новая кнопка/hint и второй hidden-контейнер `flora-chat-devices-convert-labels` (лимит 26 атрибутов на элемент); `config_attr` читает новый контейнер. |
| i18n | 4 ключа `messaging.chat.devices.{convert,converting,convert_hint,converted}` × 3 locale (258 → 262); `i18n_keys.rs` перегенерирован, parity-список расширен. |
| CSS | `.flora-chat__devices-convert` / `.flora-chat__devices-hint` на токенах. |
| E2E | Сценарий `devices`: кнопка доступна только для legacy-профиля, клик даёт второй Active-ряд и переносит current-маркер, reload сохраняет новый id и убирает кнопку; seeded pending → approve → recovery-конверт не регрессировали. |

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14.
- Публичные HTTP-контракты, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не
  менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты.
- `/flora-fscp-e2e` применён: конверсия использует закреплённые `pending`/`approve` и canonical
  строку; wire не расширялся.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2 740 passed, 0 failed, 7 ignored** (+7) |
| `cargo test -p flora-client-fscp --test devices` | **17** (+6) |
| `cargo test -p flora-client-fscp --test bootstrap` | **32** (+1) |
| `cargo test -p social-web-wasm-entry --features chat --lib` | 75 |
| `cargo test -p social-web-view --lib --all-features` | 45 |
| `cargo test -p flora-tokens --test parity` | 6 (262 keys × 3 locales) |
| `cargo run -p flora-contracts-schema -- check` / `generate --check` | 10 schemas / 18 artifacts |
| `node tools/check_path_names.mjs` | 2 904 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — тот же pre-existing mobile RN-entry residual |
| Chat artifact | `9ba1a445d82494cc` 2 019 359 B wasm / **661 148 B gzip**; route group 2 093 976 B raw / 675 440 B gzip (`chat` ≤1.3 MB, UI ≤0.7 MB, route group ≤2.0 MiB, headroom 3 176 B) |
| Browser E2E (final artifact) | chromium full **18/18**; firefox full **18/18**; webkit **15 ran + 3 skipped** (`voice`/`video`/`video-transcode`); `devices` 3/3 движка |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0; `bridge_e2e` axe 0 critical/serious |
| Hydration | `hydration_e2e --g2-smoke` green |

Сценарий `devices` проверяет: миграцию legacy-привязки и один current-маркер; доступную кнопку
конверсии только у legacy-профиля; клик → `POST pending` + `POST approve`, второй Active-ряд и
current-маркер на нём; reload → кнопка скрыта, current-маркер на том же ряду; затем seeded pending
→ approve → `POST recover-key` с конвертом, без регрессий.

### Residual

- Genesis-строку нельзя отозвать без потери legacy-привязки `user_e2e_keys` — продуктовое
  решение (revoke genesis + повторный recovery-flow).
- **P6-2z** — push-уведомление старому устройству (нет push-инфраструктуры; P6-4/P7); key-backup
  heal с паролем (proven-password seam); repeated recovery уже-`recovered` epoch set
  (commitment 409) — продуктовое решение/new epoch.
- Stickers по D-P6-2-1; collage сверх 4, voice/video-коллажи, DOM-to-image share export и
  media-origin signed URL — P6-4; FRC-V/FRC-I decode — P7-4; групповой голос/фото/видео; WebKit
  recording/video E2E; organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security
  sign-off, 30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура;
  host-only `flora-client-web` nonce-test residual. **P6-2 не закрыт; production chat cut не
  объявлен; изменения волны не закоммичены.**

## Slice P6-4a — message share export (2026-11-26)

- **Вход:** HEAD `5e35ce6` (`p6-2z`), дерево чистое. Production cutover/G2/P4/P5 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire/контракты/БД не менялись;
  stickers, signed URL plaintext-медиа, voice/video-коллажи и share постов не появлялись.
- **Модель:** `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P6-4a | message share export | opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part;
  stickers, signed URL, voice/video collages, feed share — residual) | гейты ниже | canvas card
  1080×1350; 4 photos on demand; fillText + taint probe; Firefox download allowance`

### Решение

Записано в [`p6_2_decisions.md`](p6_2_decisions.md) **D-P6-4-1**. Карточка рисуется из canvas-примитивов
(`fillText`, cover-crop расшифрованных `Blob`), а не снимком DOM: текст сообщения остаётся данными,
разметка не парсится, медиа не уходит на сервер. Кнопка `Share` есть у каждого читаемого сообщения;
locked-плейсхолдер её не получает. Карточка: вордмарк, отправитель/дата, текст (до 14 строк с `…`),
до 4 фото (fetch+decrypt через bridge, если фото ещё не открыто), строки voice/video с длительностью,
футер. Цвета/шрифт — живые CSS-токены, hex не хардкодится. После draw — `getImageData(0,0,1,1)`
как runtime taint-check. Экспорт один в полёте; смена чата/idle-lock/lock/logout сбрасывают его
(generation-счётчик, временные blob URL отзываются). Download отдаётся как
`application/octet-stream`, чтобы Firefox не считал PNG-блоб навигацией; sandbox iframe получил
`allow-downloads`, top-level opener — `blob:` в `frame-src` (записано в
[`csp.md`](../security/csp.md)).

### Что сделано

| Часть | Изменение |
| --- | --- |
| Kernel (host) | `chat_share` — normalise/wrap/hard-break, обрезка с `…`, media grid, cover-crop, безопасное имя файла; 7 unit-тестов. |
| Canvas (wasm) | `web_share` — палитра/font из CSS, загрузка и декодирование фото, cover-crop draw, taint-probe, PNG-энкод, anchor-download, busy/generation/reset. |
| Chat DOM | `render_thread` — `Share` с `aria-label`, делегированный клик по `[data-share]`, сброс на смену чата/lock/idle/logout. |
| SSR/i18n | 5 ключей `messaging.chat.share*` × 3 locale (262 → 267), hidden-узел `flora-chat-share-labels`, статус `flora-chat-share-status`; `i18n_keys.rs` перегенерирован |
| CSS | `.flora-chat__message-actions`, `.flora-chat__share`, `.flora-chat__share-status` на токенах |
| Firefox | `sandbox` iframe: `allow-downloads`; opener CSP `frame-src … blob:`; download-блоб `application/octet-stream` |
| E2E | Новый сценарий `share`: текстовая карточка, 7 замеров, фото-карточка с on-demand fetch, markup-looking payload без исполнения, axe. |

### Границы

- Новых крейтов нет (76); `tools/architecture.toml` не менялся; validator 76/14.
- Публичные HTTP-контракты, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не менялись;
  `products/fscp/ts`/`apps/web/lib/fscp` не тронуты. i18n — аддитивные ключи.
- `/flora-fscp-e2e` применён: wire не расширялся; share использует уже закреплённый media fetch.

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo clippy -p social-web-wasm-entry --features chat --target wasm32-unknown-unknown -- -D warnings` | ok |
| `cargo test --workspace` | **2 740 passed, 0 failed, 7 ignored** |
| `cargo test -p social-web-wasm-entry --features chat --lib` | **82** (+7: wrap/hard-break/clip/grid/cover/filename/normalise) |
| `cargo test -p social-web-view --lib --all-features` | 45 |
| `cargo test -p flora-tokens --test parity` | 6 (267 keys × 3 locales) |
| `node tools/check_path_names.mjs` | 2 906 paths, baseline 0 |
| `node tools/doc_lint.mjs` | 135 files, 0 broken |
| `node tools/check_fscp_purity.mjs` | 0 violations |
| `node tools/check_client_web_features.mjs` | map exact (`fscp` wasm 89) |
| `node --test tools/*.test.mjs` | 178/178 |
| `pwsh tools/validate_architecture_rust.ps1` | 76 crates |
| `python tools/architecture_docs.py --check` | 76 + 0 planned / 29 |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `npm run typecheck` | ok |
| `npm run lint` | 0 errors (30 pre-existing mobile warnings) |
| `npm test` | 1 083/1 084 — тот же pre-existing mobile RN-entry residual |
| Chat artifact | `e6b31975ea77a887` 2 070 162 B wasm / **674 990 B gzip**; route group 2 150 604 B raw / **690 074 B gzip** (`chat` ≤1.3 MB, route group ≤2.0 MB) |
| `bridge_e2e` (final artifact) | chromium full **19/19**; firefox full **19/19**; webkit **16 ran + 3 skipped** (`voice`/`video`/`video-transcode`); `share` **3/3 движка** |
| Share budget | p95 **17 / 7 / 25 ms** (Chromium/Firefox/WebKit) при бюджете 300 ms; PNG 1080×1350, фото-карточка >8 KB, asset fetched on demand |
| a11y | `ax_smoke --spawn-shell --session --axe` 30/30 × 3, axe 0; `bridge_e2e` axe 0 critical/serious |
| Hydration | `hydration_e2e --g2-smoke` 3/3 движка, green |

Сценарий `share` проверяет: `Share`/accessible name; скачанный PNG 1080×1350 и >10 KB; имя
`flora-message-*`; 7 замеров и p95 ≤300 ms; фото-карточка скачивается без открытия bubble и
делает ровно один `GET image-assets`; текст с `<img onerror=…>` рисуется буквально и не ставит
sentinel; axe 0. Скриншоты карточек — `artifacts/p6_2/share-{text,photo,payload}-*.png`.

### Residual

- Stickers по D-P6-2-1; collage сверх 4; voice/video-коллажи; media-origin signed URL для
  plaintext-медиа — P6-4; feed share ждёт реального post surface (сейчас `/feed` — фикстура).
- FRC-V/FRC-I decode — P7-4; групповой голос/фото/видео; WebKit recording/video E2E;
  key-backup heal (proven-password seam), repeated recovery, genesis revoke, push;
  organizer cache cleanup, messaging DNS/TLS/provisioning, Redis HA, security sign-off,
  30-day canary, G2/perf chat-страницы; `MeResponse` в `/profile` — pilot-фикстура.
  **P6-2/P6-4 не закрыты; production cutover не объявлен; изменения волны не закоммичены.**
