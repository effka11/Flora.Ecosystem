# ADR-06 — Web shell session: BFF-lite, `__Host-` cookies, CSRF

- Статус: accepted
- Дата: 2026-11-10
- Ревизия: 2026-11-10 (revision 5 — Bearer-only `flora-api`, media-cookie не выпускается, SSE lifetime/topology, forwarded headers)
- Владелец: владелец Web совместно с владельцем безопасности
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §8.3, §9.2, W7a, §12

## Контекст

Сегодня браузерный вход идёт через Next.js-прокси. Production-прокси уже использует `__Host-flora_refresh` и `__Host-flora_media_access` с `HttpOnly`, `SameSite=Strict`, `Priority=High` ([`apps/web/lib/flora_api_proxy.ts`](../../apps/web/lib/flora_api_proxy.ts) строки 31–35, 65, 76). При этом `apps/web/lib/session_store.ts` (строки 8–9, 326–339) хранит `flora_access_token` и `flora_refresh_token` в `localStorage` — это XSS-доступный слой.

Целевой веб-шелл (W7a) — отдельный deployable за nginx. Ему нужен контракт сессии, который работает для SSR, wasm, SSE и per-route dual-run Next.js ↔ Rust shell, не вводя новый stateful-сервис.

`flora-api` уже поддерживает retry-safe refresh: `auth_refresh_replays` и `compose_with_replay` возвращают тот же replacement refresh при конкурентных повторах в grace-окне. Это снимает необходимость в server-side session store для ротации.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. BFF с server-side session store | Полный контроль сессии, мгновенный revoke | Новый stateful-сервис (Redis/Postgres), sticky sessions, отдельный lifecycle, стоимость |
| B. BFF-lite: HttpOnly `__Host-` access + refresh cookies; shell ставит bearer | Нет нового store; SSR/wasm/SSE работают с одного origin; токены не в `localStorage`; multi-instance | CSRF становится главным риском; access-cookie — bearer-credential в cookie |
| C. Тонкий прокси: access-токен только в wasm-memory | Нет access-cookie | SSR не имеет токена; refresh на каждый SSR-запрос; сложнее dehydrated state |

## Решение

Принимается **вариант B — BFF-lite без server-side session store**.

### Cookie-контракт

Production-имена:

| Cookie | Назначение | Атрибуты |
| --- | --- | --- |
| `__Host-flora_refresh` | refresh | `HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=604800; Priority=High` |
| `__Host-flora_access` | access для shell → `flora-api` | `HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=900; Priority=High` |
| `__Host-flora_csrf` | CSRF double-submit | `Secure; SameSite=Strict; Path=/; Max-Age=604800` (читается wasm) |

`__Host-flora_media_access` в target **не выпускается**: `__Host-` не даёт path-scope, а отдельный media-токен расширяет поверхность. Media-запросы идут через shell с `__Host-flora_access` → Bearer. Legacy bare `flora_refresh`/`flora_media_access` принимаются один релиз и очищаются; `flora-api` в target — **Bearer-only** и не читает cookies.

`__Host-` требует `Secure`, `Path=/` и запрещает `Domain`; `Path=/api` с `__Host-` невозможен. Dev использует bare-имена без `Secure`.

### Auth-поток

1. Браузер логинится через shell; shell вызывает `flora-api` auth и ставит `__Host-` cookie.
2. Shell читает `__Host-flora_access` и ставит `Authorization: Bearer` при проксировании в `flora-api`.
3. На 401 shell делает один refresh через `__Host-flora_refresh`, обновляет оба cookie и повторяет запрос. Конкурентные refresh безопасны благодаря `auth_refresh_replays`.
4. SSR и wasm используют один origin. wasm не хранит токены; `localStorage` для access/refresh запрещён.
5. mobile/Desktop — bearer из OS secure store, напрямую в `flora-api`; cookie не используются.

### CSRF

`__Host-flora_csrf` + `X-CSRF-Token`; shell проверяет токен, `Origin` и `Sec-Fetch-Site` на мутациях. State-changing GET запрещены. CSRF-cookie не HttpOnly, чтобы wasm мог прочитать токен; токен ротируется при login/refresh.

### Route table и trust boundary

- Browser-трафик идёт только через shell; `/api/*` браузера проходит через shell.
- mobile/Desktop ходят в `flora-api` напрямую (отдельный hostname/port) с bearer.
- `flora-api` в target не принимает browser cookie-auth: W7a удаляет cookie-fallback `optional_bearer_jwt`; прямой запрос с `__Host-flora_media_access`/`flora_media_access` → 401.
- Shell не ходит в БД и не импортирует модули Social; только `flora-api` по HTTP.
- Shell выставляет `X-Forwarded-For` (первый hop — client IP) и `X-Flora-Client: web/{version}`; client-supplied XFF не доверяется.

### SSR, SSE, кэш

- SSR использует `flora-client-server` и те же cookie; при истечении access — refresh-on-401.
- SSE идёт через shell; upstream heartbeat — 25 с (`architecture.md` §4.6), `proxy_read_timeout` ≥ 60 с. Соединение живёт ≤ 15 min (access TTL), затем shell закрывает его, клиент переподключается и проходит refresh; multi-instance — sticky per user или broker.
- nginx: `proxy_buffering off`, `proxy_cache off`, `X-Accel-Buffering: no`.
- Аутентифицированный SSR — `Cache-Control: private, no-store`, `Vary: Cookie`; dehydrated `ClientCacheSnapshot` не содержит ключей, токенов и E2E-plaintext.

## Последствия

- Контракт применяется сначала к текущему Next.js-прокси (W2b), затем к Rust shell (W7a).
- `localStorage` для access/refresh удаляется; миграция очищает `flora_access_token`, `flora_refresh_token`, `flora_expires_at`, `flora_session_v1`.
- Появляется access-cookie; CSRF-защита обязательна для всех мутаций.
- Multi-instance HTTP работает без session store: токены самодостаточны, refresh replay — в БД Auth. SSE требует sticky per user или broker; иначе события теряются.
- Revoke сессии выполняется через `flora-api` (refresh/session status); shell не хранит состояние. Access-cookie живёт ≤ 15 мин, поэтому revoke вступает в силу не позднее следующего refresh.
- W7a DoD: cookie/CSRF/SSE fixture, тест login → cutover → refresh → SSE, прямой cookie-запрос к `flora-api` → 401, SSE lifetime ≤ 15 min и multi-instance-топология, `X-Forwarded-For`/`X-Flora-Client`, security review/pen test shell, header allowlist, cache headers.
- W8 Gov повторяет контракт на отдельном origin; cookie изолированы origin'ом.

## Пересмотр

Триггеры: W7a security review; появление требования мгновенного server-side revoke; рост CSRF-инцидентов; переход на OAuth/внешний IdP. Дата пересмотра — после W7a и перед W8.
