# ADR-07 — Web shell errata: XFF, SSE, 401, media, external IdP

- Статус: accepted
- Дата: 2026-11-10
- Владелец: владелец Web совместно с владельцем безопасности
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §8.3, §9.2, §11 (W7a), §12; [`ADR-06`](ADR-06-web-shell-session.md)

## Контекст

ADR-06 принял BFF-lite: браузер ходит только в shell, access/refresh — `__Host-` HttpOnly cookie, `flora-api` — Bearer-only, server-side session store не вводится. Ревизия 6 `next-architecture.md` выявила пять мест, где текст ADR-06 и план расходятся или недоговаривают trust boundary:

- владелец `X-Forwarded-For` (nginx или shell);
- время жизни SSE и поведение при multi-instance;
- повтор запроса после 401 (только idempotent или любой);
- media-cookie и media-proxy;
- внешний IdP при `SameSite=Strict`.

Без фиксации этих правил W7a закрывается с разным поведением в Next.js-прокси и Rust-shell, а security review проверяет разные контракты.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить ADR-06 без изменений, решать по месту | Нет нового документа | Дрейф trust boundary; разные правила в двух шеллах; pen test без единого контракта |
| B. Errata ADR-07: один владелец XFF, одно правило 401/SSE/media, отдельный OAuth state-cookie | Единый контракт для W7a/W8; не меняет BFF-lite; проверяемо тестами | Нужен baseline SSE в W0a |
| C. Новый BFF с server-side session store | Мгновенный revoke | Новый stateful-сервис; противоречит ADR-06; дороже |

## Решение

Принимается **вариант B**. ADR-06 остаётся в силе; ниже — нормативные уточнения.

### 1. `X-Forwarded-For`

- nginx перезаписывает `X-Forwarded-For: $remote_addr`.
- Shell доверяет XFF только от localhost/configured CIDR (allowlist) и **не выставляет** XFF сам.
- Client-supplied XFF игнорируется; `X-Flora-Client` — advisory, не auth.

### 2. 401 и refresh

- Shell делает один refresh через `__Host-flora_refresh` и повторяет **только** `GET`/`HEAD`/`OPTIONS`.
- `POST`/`PATCH`/`DELETE` при 401 возвращаются клиенту; повтор мутации — только с `Idempotency-Key` (отдельное изменение публичного контракта).
- `auth_refresh_replays` защищает refresh, а не прикладную операцию.

### 3. SSE

- Соединение живёт ≤ `min(access-cookie TTL, Jwt:AccessTokenMinutes, 1..60)`; затем shell закрывает его, клиент переподключается и проходит refresh.
- Кадр несёт `id: <cursor>`; hub держит per-user ring buffer; реконнект с `Last-Event-ID` — replay из окна, иначе `event: resync` + REST sync.
- W7a topology: **sticky per user**. Broker (Redis pub/sub) вводится при >1 shell instance; выбор фиксируется в W0a вместе с baseline concurrent SSE/reconnect (профиль `server-ref`, ≥1k соединений).
- Signals — инвалидационные подсказки, exactly-once не требуется.

### 4. Media

- Shell проксирует только media-маршруты `flora-api` по media-id, не произвольные URL.
- `__Host-flora_media_access` не выпускается; media идёт с `__Host-flora_access` → Bearer.
- Pass-through `Range`/`If-None-Match`/`If-Range`; ответы `206`/`Content-Range`/`Accept-Ranges`/`ETag`; streaming без полной буферизации; лимиты размера, read/upstream timeout; `Cache-Control: private, max-age=…`, `Vary: Cookie`.

### 5. Внешний IdP

- `__Host-flora_access` и `__Host-flora_refresh` остаются `SameSite=Strict`.
- OAuth/внешний IdP использует отдельный короткоживущий `__Host-flora_oauth_state` с `SameSite=Lax`, `HttpOnly`, `Secure`, `Path=/`, `Max-Age=600`; сессия ставится после валидации state.
- `SameSite=Lax` на refresh/access не вводится; при top-level возврате IdP работает только state-cookie.

## Последствия

- W7a/W8 DoD: cookie/CSRF/SSE fixture, 401 только idempotent, media Range/SSRF, XFF spoof/CIDR, OAuth state-cookie.
- W0a: baseline concurrent SSE/reconnect на `server-ref`; порог перехода на broker.
- Next.js-прокси и Rust-shell используют один контракт; per-route dual-run не разлогинивает пользователей.
- ADR-06 не редактируется; ADR-07 — его errata.

## Пересмотр

Триггеры: W7a security review/pen test; рост concurrent SSE выше порога; переход на OAuth/внешний IdP; появление второго shell instance без sticky.
