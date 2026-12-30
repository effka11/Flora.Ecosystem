# server — shared Rust shell

Канонический путь shell — `apps/_shared/server`. Промежуточного `web/` нет: `apps/_shared/web/server` не создаётся.

Крейт `flora-shell` — host-side библиотека: `apps/* → apps/_shared/server` разрешено, обратное — нет; бизнес-логики здесь нет ([`next_architecture.md`](../../../next_architecture.md) §10.1).

## Статус

P4-2a foundation + P4-2b + P4-3 + P4-3 live + P4-4 (agent-часть): крейт и thin binaries есть; production cutover **не включён** — текущий front-door остаётся `apps/web`/`apps/gov`.

P4-3 live: `front_door` — opt-in render path для residual Next.js public pages. Монтируется как fallback `public_router` только при `SHELL_FRONT_DOOR_UPSTREAM` + `SHELL_FRONT_DOOR_ROUTES`; деплой без конфига ведёт себя как раньше, `/_internal/upstream/*` data plane и cutover не включались.

P4-4 host: проверка service identity вынесена в host-neutral `libs/service_auth`, и `flora-api` монтирует guard на `/_internal/*` тем же кодом ([`libs/service_auth`](../../../libs/service_auth/readme.md)). Публичный API этого крейта не изменился: константы, `ServiceClaims` и `ServiceTokenError` реэкспортируются, issuer/refresh/rotation остаются здесь.

| Что | Пункт плана | Статус |
| --- | --- | --- |
| generated `shell-contract`/`bff-contract` schema (`artifacts/contracts/{shell,bff}` → `schema/`) | P1-6 | сделан |
| `ShellPolicy`, cookies/CSRF/CSP baseline, header hygiene | P4-2a | сделан |
| listener/route partition (`public`/`_internal`), `UpstreamContext` key ring + rotation, `/_internal/keys/upstream` | P4-2a | сделан |
| epoch-check re-home `/api/fscp/epoch-check` → `flora-api /_internal/fscp/epoch-check` (same-origin + CSRF + rate-limit + session Bearer) | P4-2a | сделан |
| thin binaries `apps/social_web/server`, `apps/gov_web/server` (`--check` smoke) | P4-2a | сделан |
| `token_ring` — один key ring для всех shell-токенов; `TokenSigner` — шов для KMS | P4-2b | сделан |
| service JWT (`aud=flora-api-internal`, EdDSA, TTL ≤5 min, refresh 50%, overlap, ротация/отзыв, non-shell `403`/`404`; заголовок уходит на epoch-check hop) | P4-2b | сделан (in-process ключ; KMS — infra) |
| `ReplayStore` port (`SET NX PX`-семантика, хэш ключа, TTL/sweep, `bridge:`/`form:`/`rate:`) + in-memory dev + Redis adapter, fail closed | P4-2b / P0-D11 | сделан (Redis HA — infra) |
| `form_token` (`aud=web-form`, 30/60 min, single-use, anonymous binding, idempotency 10 min, in-flight `409`, after-window `403`, skew, `no-store`) | P4-2b / P0-D11 | сделан (after-window `DEFAULT_AFTER_WINDOW_POLICY = Forbidden`; P0-D11 implemented 2026-11-22) |
| `form_rate_limit` (per-IP+route fixed window minute/day над `ReplayStore::increment_with_ttl`; `Allow`/`Limited`/`Unavailable`, fail closed; 10/min и 100/day — операционные) | P0-D11 | сделан; live-wiring в `/login` (P6-1) |
| `form_runtime` (gate + anonymous limiter над одним `ReplayStore`; объект-порт для `ShellState`) | P6-1 | сделан (memory/Redis adapter; Redis HA — infra) |
| `sessions` (server-side session registry: opaque id → access/refresh, TTL/cap, `Debug` без токенов) | P6-1 | сделан (in-memory; shared Redis — auth-edge cutover residual) |
| `auth_upstream` (shell → `flora-api` `POST /api/auth/login`; generated auth DTO copy, timeout/body cap/no redirects, credential verdict vs upstream fault) | P6-1 | сделан (live `/login`; refresh/logout — residual) |
| `content_upstream` (`POST /api/auth/posts`; generated feed command DTO copy, server-side Bearer, timeout/body cap/no redirects, `401` drops the shell session) | P6-1 | сделан (live `/feed/compose`) |
| `bridge_ticket` (128-bit hex, TTL ≤60 s, origin/session/user binding, atomic consume, fail closed `401`) | P4-2b | сделан (bridge token/exchange — P6-2) |
| `bridge_token`/`bridge_gate` (opaque `aud=messaging` токен TTL 300 s, ticket issue/exchange, CORS allow-list, epoch-check под bridge scope) | P6-2a | сделан (agent-часть; browser handshake — residual) |
| `messaging_proxy` (`/api/messaging/*` через bridge token → session Bearer, allow-list заголовков, streaming тела/ответа, path-escape guard, отдельный rate limit) | P6-2b | сделан (agent-часть; chat route group — residual) |
| `RenderContext` с `form_token` проверяется по подписи и wrapper-полям | P4-2b | сделан (form trust — P0-D10) |
| final `form_token`/`RenderContext` contract fields | P0-D10/P0-D11 | content 2026-11-22 (mitigate + `403`); named sign-off pending; схема не менялась |
| upstream HTML allowlist rewriter (`upstream_html`: `ammonia`/html5ever, allowlisted tags/attrs/schemes, sanitized-subset reader, fail-closed post-condition) | P4-3 | сделан (agent-часть) |
| upstream response hygiene (`upstream_response`: strip `Set-Cookie`/CSP/cache/body-identity, redirect allowlist, shell page headers after rewrite) | P4-3 | сделан |
| upstream kill switch (`kill_switch`: per-route + global, `503`/maintenance, no raw pass-through) | P4-3 | сделан (state/policy; wiring — live) |
| data-plane cache + `ClientCacheSnapshot` (`data_plane`: `private, no-store` + `Vary: Cookie`, version mismatch → fetch) | P4-3 | сделан (схема не расширялась) |
| no-JS form contract (`no_js_form`: schema, hidden form token/CSRF, honeypot, min-fill-time, `303`/re-render, compromised-upstream `403`) | P4-3 / P0-D11 | сделан; live `/login` submit (P6-1) |
| front-door render path (`front_door`: env-gated upstream base + allowlist path-префиксов, GET/HEAD, shell skeleton, CSP nonce, redirect allowlist, `UpstreamGate` до fetch, `502`/`503` без деталей, access-log без query/заголовков) | P4-3 live | сделан (agent-часть; монтируется fallback'ом `public_router` только при конфиге) |
| Next.js cutover, `/_internal/upstream/*` data plane, SSR/page render, asset pipeline | P4-3 live / P4-1b/P5-1 | не начат |
| SSE proxy substrate (`sse`: framing, per-user cursor/replay window, `resync`, connection caps, Redis bus for >1 instance; `SseEnvelope` final) | P4-4 | сделан (agent-часть; route/upstream transport — live) |
| media signed-URL contract (`media-signing-contracts::url`: canonical string, TTL/scope/owner/kid, URL parse/format, response+batch validation) | P4-4 | сделан (agent-часть; keys/signer/registry — residual) |
| per-module media signing/access, `/_internal/media/sign`, native `/media/sign`, media-byte route, media origin | P4-4 | **не начат**: media-id registry/kind resolution требует решения; listener split и provisioning — host/infra |
| Redis HA provisioning, KMS key distribution, security review | human/infra | отложено; см. [`shell_degradation.md`](../../../documents/security/shell_degradation.md) |

`flora-ui` и токены сюда не попадают: UI — [`../ui/readme.md`](../ui/readme.md), единственный token-крейт — `libs/flora_tokens` (P4-1a).

## Модули

| Модуль | Роль |
| --- | --- |
| `policy` | `ShellPolicy` social/gov: origin, cookie, CSRF, form-token TTL, rate limit |
| `cookies`, `csrf`, `csp`, `headers` | `__Host-` cookies, double-submit CSRF, CSP baseline, strip клиентских `X-Flora-*`/`Authorization`/cookies |
| `token_ring` | active/retiring `kid` ring, подпись/проверка, `public_ring` |
| `upstream_context` | `UpstreamContext` (`aud=web-upstream`, TTL 30 s, read-only) |
| `render_context` | `RenderContext` (`aud=web-render`, TTL 60 s) + встроенный `form_token` |
| `service_jwt` | service identity shell → `flora-api`, `ServiceTokenProvider` (refresh 50%), guard и probe-контракт; правила проверки — `libs/service_auth` (общий код с `flora-api`) |
| `replay_store` | atomic TTL registry: `InMemoryReplayStore` (dev), `RedisReplayStore`, `increment_with_ttl` для `rate:` окон |
| `form_token` | выпуск/проверка токена, `FormSubmissionGate` (single-use + идемпотентность, after-window `403`) |
| `form_runtime` | gate + anonymous лимитер над одним `ReplayStore`; `FormFlowPort` для `ShellState` |
| `sessions` | server-side session registry (opaque id → access/refresh, TTL/cap) |
| `auth_upstream` | shell → `flora-api` login через generated `flora-client-api-contracts` DTO |
| `content_upstream` | shell → `flora-api` `POST /api/auth/posts` через generated `CreatePostRequest`/`CreatePostResponse`; Bearer из server-side session |
| `form_rate_limit` | anonymous no-JS лимитер per IP+route (minute/day) поверх `ReplayStore`, fail closed |
| `bridge_ticket` | одноразовый ticket для messaging origin |
| `bridge_gate`, `bridge_token` | ticket issue/exchange + opaque bridge token (`aud=messaging`, TTL 300 s), CORS/preflight allow-list |
| `messaging_proxy` | `/api/messaging/*` → `flora-api` с session Bearer: allow-list заголовков, streaming тела/ответа, path-escape guard, отдельный rate limit |
| `epoch_check` | `/api/fscp/epoch-check` прокси с session Bearer + service identity |
| `assets` | route-group registry (`social`/`messaging`): verified manifest, hash-pinned loader/wasm, gzip/ETag, `CORP`; `from_dir_with_route_group` + `serve_from` (P6-2c) |
| `upstream_html` | allowlist rewriter: разрешённые теги/атрибуты/схемы, drop subtree для executable/foreign content, `rel=noreferrer`, `id` prefix, строгий reader и fail-closed post-condition |
| `upstream_response` | strip `Set-Cookie`/CSP/`Cache-Control`/`Location`-allowlist, shell CSP/COOP/nosniff после rewrite |
| `kill_switch` | per-route/глобальный стоп upstream, `503`/maintenance с `no-store`, без `Retry-After` |
| `data_plane` | `private, no-store` + `Vary: Cookie`, `ClientCacheSnapshot` parse/decision/embed |
| `no_js_form` | `FormSchema`, hidden form token/CSRF, honeypot/min-fill-time, `303`/re-render, `403` на mutation |
| `front_door` | opt-in residual Next.js render path: allowlist префиксов, GET/HEAD, `strip_client_identity`, rewriter + shell skeleton, response hygiene/redirect allowlist, kill switch до upstream, fail-closed `502`/`503`, access-log без query |
| `sse` | `SseEnvelope` → SSE frame, per-user cursor/replay window (256/256 KB), `resync`, caps; `SseBus` + Redis adapter (shared cursor/replay + cross-instance live relay на pub/sub; relay gap → cursored `resync`) |

## Локальный запуск (scaffold)

Локальный веб-дебаг (Zed «Flora Social Web: Debug» / VS Code «Flora Social: Web Dev»):
`scripts/web_dev_localhost.ps1` поднимает `social-web-server` на `http://localhost:3000`
против локального `flora-api` :5290 и сам собирает hydrate-wasm, если ассеты отсутствуют
или устарели (`-RebuildWasm`, `-SkipWasm`, `-Check`). Next.js rollback/dev остаётся в
`scripts/web_next_dev_localhost.ps1`.

```sh
cargo run -p social-web-server -- --check      # policy summary, без listener
cargo run -p social-web-server                 # public 127.0.0.1:8081
SHELL_INTERNAL_LISTEN=127.0.0.1:9081 cargo run -p social-web-server
SHELL_FRONT_DOOR_UPSTREAM=http://127.0.0.1:3000 \
  SHELL_FRONT_DOOR_ROUTES=/blog,/news \
  cargo run -p social-web-server               # front door на public listener
```

Env: `SHELL_PUBLIC_ORIGIN`, `FLORA_API_INTERNAL_BASE`, `SHELL_FORM_TOKEN_TTL_SECONDS`, `SHELL_EPOCH_CHECK_LIMIT`, `SHELL_FORM_RATE_LIMIT_PER_MINUTE`, `SHELL_FORM_RATE_LIMIT_PER_DAY`, `SHELL_FORM_MIN_FILL_SECONDS`, `SHELL_LISTEN`, `SHELL_INTERNAL_LISTEN`, `SHELL_MESSAGING_ORIGIN` (пусто — bridge и прокси `/api/messaging/*` выключены), `SHELL_BRIDGE_RATE_LIMIT` (ticket/exchange и bridge-пути, по умолчанию 30/min на IP), `SHELL_MESSAGING_PROXY_LIMIT` (`/api/messaging/*` через bridge token, по умолчанию 600/min на IP), `SHELL_SSE_CONNECT_LIMIT` (`/api/events` — открытие SSE-соединений, по умолчанию 60/min на IP; caps 4/user и 32/IP задаёт hub), `SHELL_UPSTREAM_KID`, `SHELL_UPSTREAM_SEED` (hex; иначе генерируется in-process), `SHELL_SERVICE_KID`, `SHELL_SERVICE_SEED` (hex; иначе генерируется in-process), `SHELL_SERVICE_ISS`, `SHELL_SERVICE_SUB`, `FLORA_REPLAY_REDIS_URL` (shared form/replay store; без неё — in-memory dev), `FLORA_SSE_REDIS_URL` (shared SSE cursor/replay и live relay между инстансами; без неё — single-instance), `FLORA_SSE_REDIS_PREFIX` (default `flora:<app>`: `flora:social` / `flora:gov`), `FLORA_SSE_REPLAY_TTL_SECONDS` (default 900), `SHELL_ROUTE_ROOT`, `SHELL_ROUTE_LOGIN`, `SHELL_ROUTE_FEED`, `SHELL_ROUTE_PROFILE_PUBLIC`, `SHELL_ROUTE_RULES`, `SHELL_ROUTE_PEOPLE`, `SHELL_ROUTE_PROFILE`, `SHELL_ROUTE_SETTINGS`, `SHELL_ROUTE_COMPOSE`, `SHELL_ROUTE_NOTIFICATIONS`, `SHELL_ROUTE_MESSAGES` (`0`/`off` — rollback: соответствующий route не монтируется, его ведёт front door). Front door: `SHELL_FRONT_DOOR_UPSTREAM` (без него путь выключен), `SHELL_FRONT_DOOR_ROUTES` (обязателен при включённом upstream), `SHELL_FRONT_DOOR_TIMEOUT_SECONDS`, `SHELL_FRONT_DOOR_MAX_BODY_BYTES`, `SHELL_FRONT_DOOR_TITLE`. `SHELL_DEV_WEB_DIR` (только dev: путь к `apps/web` — shell раздаёт `/_next/static/*` и `/logo-mark.svg`; в prod не задаётся, этими путями владеет nginx). Dev session store пуст без `SHELL_DEV_SESSION_ID` + `SHELL_DEV_ACCESS_TOKEN`; секреты и токены не печатаются. Front-door hop рассчитан на private/loopback `http`; TLS-backend в `flora-shell` не включён — терминация TLS остаётся на инфраструктуре.

Redis-adapter проверяется только на живом dev-инстансе: `FLORA_REPLAY_REDIS_URL=redis://127.0.0.1:6379/0 cargo test -p flora-shell redis_adapter`. SSE bus (shared replay + live relay) — той же переменной окружения: `FLORA_SSE_REDIS_URL=redis://127.0.0.1:6379/0 cargo test -p flora-shell redis_bus_is_shared`. Без переменной тесты пропускаются — HA/multi-instance evidence остаётся infra/human residual.

## Ссылки

- [`schema/readme.md`](schema/readme.md) — сгенерированные контракты shell/bff
- [`../readme.md`](../readme.md) — split `apps/_shared`, не создаваемые пути
- [`documents/security/web_upstream_trust.md`](../../../documents/security/web_upstream_trust.md) — контексты/форма/header hygiene
- [`documents/security/shell_degradation.md`](../../../documents/security/shell_degradation.md) — матрица деградации и runbook
- [`documents/security/csp.md`](../../../documents/security/csp.md) — CSP baseline
