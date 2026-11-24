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

### Residual (P6-2 не закрыт)

- **Chat route group**: `chat` профиль/`wasm-entry` на messaging origin, Leptos `/messages`, один артефакт на route group и его бюджет.
- **Messaging proxy**: `/api/messaging/*` через shell (bridge token → `flora_access` → Bearer), SSE/limit'ы, origin-bridge матрица для proxy-путей.
- **Browser handshake**: iframe/separate-window, `postMessage` ticket/`bridge:renew`/`bridge:lock`, ticket-in-URL absence проверка на клиенте.
- **Bootstrap**: новые device keys, approve активным устройством, key-backup restore, wipe shell-origin chat keys, organizer-cache cleanup, shadow chat-kinds discard; canary consumer.
- **Human/infra**: messaging-origin provisioning (DNS/TLS/cookie domain/origin allow-list), Redis HA, security sign-off, 30-day canary, G2.
- `MeResponse` пока не используется страницами (`/profile` own всё ещё на pilot-фикстуре); real-data loading, viewer UI и 2FA status — отдельные срезы.
