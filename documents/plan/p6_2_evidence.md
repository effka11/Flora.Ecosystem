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
