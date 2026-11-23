# Form-token contract — P0-D10/P0-D11 (accepted content 2026-11-22)

**Статус:** **accepted (content 2026-11-22; named sign-off security + web — `<fill>`/`<fill>`).** Нормативная запись перенесена в [`web_upstream_trust.md`](web_upstream_trust.md) §7; здесь остаются детальный порядок обработки, матрица статусов, cache-политика, anonymous rate-limit и тест-план. **Реализация (agent, 2026-11-22):** after-window `403`, `rate:`-счётчики в `ReplayStore`, `FormRateLimiter`, honeypot/min-fill-time; live form-route wiring — residual.

**Контекст:** Next.js остаётся upstream-renderer за Rust shell; shell — единственный auth edge и единственный владелец `form_token`. Компрометация Next.js не должна давать обход form-token.

**Источники:** [`web_upstream_trust.md`](web_upstream_trust.md) (form_token, replay 10 min, in-flight 409); [`implementation_plan.md`](../plan/implementation_plan.md) P0-D10/P0-D11, P4-2b; [`origin_bridge.md`](origin_bridge.md).

## 1. Детерминированный порядок обработки (P0-D11)

Порядок фиксирован; любая реализация, меняющая порядок шагов, нарушает контракт.

1. **Verify** — подпись `form_token` (`aud=web-form`), `exp`, `form_id`, `route_scope`, binding к origin/session/account.
2. **Idempotency lookup** по хэшу токена (`submission_id`) — до атомарного consume.
3. **Atomic consume + in-flight marker** — `SET NX`-семантика в `ReplayStore` (`form:` keyspace).
4. **Execute** — выполнение мутации.
5. **Store result** — хранится только digest ответа + статус (не тело), TTL = окно идемпотентности (10 min).

Шаг 2 обязателен до шага 3: иначе повторный submit после завершения вернёт «in-flight» вместо cached result.

## 2. Матрица статусов

| Ситуация | Статус |
| --- | --- |
| token отсутствует / подпись неверна / `exp` истёк | `403` |
| `form_id` / `route_scope` / origin / session / account не совпадают | `403` |
| токен уже израсходован, запрос в процессе (in-flight) | `409` + `Retry-After` |
| токен израсходован, результат есть, ≤ 10 min | cached result / `303` |
| токен израсходован, результат есть, > 10 min | `403` (решение 2026-11-22) — см. §3 |
| upstream меняет набор/имена полей формы | мутация отклоняется (`403`) — см. §5 |

`403` = «нужен новый рендер формы»; `409` = «повторите позже / запрос уже выполняется». Смешивать нельзя: клиент по-разному реагирует.

## 3. Решение: `403` vs `409` после окна идемпотентности

Оба варианта совместимы с контрактом, выбор влияет на UX и на поведение no-JS.

| Вариант | Последствие |
| --- | --- |
| `403` | клиент обязан запросить новый `form_token` (новый рендер страницы); повторная мутация с тем же токеном невозможна никогда |
| `409` | допускает явный retry-путь, но требует, чтобы сервер хранил признак «результат потерян» после TTL |

**Решение 2026-11-22:** `403` (`AfterWindowPolicy::Forbidden`). Rationale: результат хранится только в окне идемпотентности, consumed-marker — до истечения токена; `409` после окна не даёт retry-пути и требовал бы tombstone сверх TTL. `409` остаётся только для in-flight. Owner: security + web — `<fill>`; date — `<fill>`.

**Реализация (agent, 2026-11-22):** `DEFAULT_AFTER_WINDOW_POLICY = AfterWindowPolicy::Forbidden`; `FormSubmissionGate::new` применяет его по умолчанию, `Conflict` — только явно через `with_after_window_policy`. Тесты — `after_window_default_is_forbidden`, `default_gate_forbids_after_the_idempotency_window`, `gate_reports_after_window_for_both_policies`; cached/in-flight пути остались на прежних тестах.

## 4. Cache-политика

- Страницы, содержащие `form_token`, отдаются с `Cache-Control: no-store` (и `Vary: Cookie`), чтобы токен не попал в shared cache.
- Data-plane ответы upstream — `private, no-store` + `Vary: Cookie` (уже в [`web_upstream_trust.md`](web_upstream_trust.md) §2).
- HTML с формой не кэшируется CDN; раздача через shell-прокси.

## 5. Trust model (P0-D10)

Решение: **accept residual** или **mitigate**. Ниже — что проверяется в каждом случае.

| Модель | Что требуется |
| --- | --- |
| accept residual | компрометация Next.js классифицируется как auth-edge incident; same-origin rendered forms — в scope; запись owner/date; residual registry |
| mitigate | shell-rendered state-changing forms / signed form schema / field allowlist; тест «compromised upstream меняет поля → mutation rejected» |

**Тест (обязателен при любой модели, если не подписан residual):** upstream пытается добавить/переименовать поле, подменить `action`, вставить `meta-refresh`, скрытый input — shell отклоняет мутацию (`403`), а не исполняет её.

**Решение 2026-11-22:** **mitigate.** Shell-owned `FormSchema`, hidden `form_token`/CSRF, field allowlist; compromised upstream → `403`. Accept residual не выбран. Owner: security + web — `<fill>`; date — `<fill>`.

## 6. Anonymous no-JS rate-limit / bot mitigation

Требуется для форм без сессии. Кандидаты (выбор — security):

- per-IP + per-route token bucket в `ReplayStore` (fail closed при недоступности стора);
- суточная квота на anonymous-форму;
- honeypot-поле + минимальное время заполнения;
- escalation → challenge (если появится, отдельным решением; v1 — без него).

Ограничение не должно блокировать legitimate no-JS сценарий (Gov long-form, TTL 60 min).

**Решение 2026-11-22:** per-IP + per-route fixed window в `ReplayStore` (fail closed) + honeypot/min-fill-time; стартовое предложение — 10/min и 100/day на IP+route; лимиты операционные. Owner: security — `<fill>`; date — `<fill>`.

**Реализация (agent, 2026-11-22):** `form_rate_limit::FormRateLimiter` поверх `ReplayStore::increment_with_ttl` (ключи `rate:`, окна minute/day, `Allow` / `Limited { retry_after_seconds }` / `Unavailable`); `no_js_form::FORM_HONEYPOT_FIELD` и `verify_submission_timing` (min-fill 3 s из `iat`); лимиты и min-fill — поля `ShellPolicy` с операционными дефолтами и env-override. Page render и live form-route wiring — residual P4-1b/route-mount.

## 7. Тест-план (P0-D11)

1. Double-submit одного токена: первый — успех, второй (в процессе) — `409`; после завершения — cached result.
2. Retry после сетевой ошибки: cached result в пределах 10 min, без повторной мутации.
3. Expiry: истёкший токен — `403`, без выполнения.
4. Чужой `form_id` / `route_scope` / origin / account — `403`.
5. После окна идемпотентности — статус из §3; поведение одинаково на no-JS и JS.
6. Атомарность consume: два параллельных запроса — ровно один execute.
7. `Cache-Control: no-store` присутствует на странице с `form_token`.
8. Anonymous rate-limit: превышение — отказ без выполнения; восстановление после окна.
9. Compromised-upstream field mutation (§5) — mutation rejected.
10. Недоступность `ReplayStore` — fail closed (мутация не выполняется).

## 8. Non-goals

- Токены не заменяют CSRF-защиту сессии — обе проверки обязательны.
- `form_token` не даёт доступа к данным: только право на одну мутацию конкретной формы.
