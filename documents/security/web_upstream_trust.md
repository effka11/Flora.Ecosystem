# Web upstream trust — Next.js за Rust shell

**Статус:** target-normative (rev 21.2). Зависит от accepted [`ADR-18`](../adr/adr_18_rust_web_ui_committed.md) и [`ADR-20`](../adr/adr_20_pre_execution_closure.md); isolation — [`ADR-10`](../adr/adr_10_web_isolation.md). Карта — [`next_architecture.md`](../../next_architecture.md) §7.1, §8.3, §9.2; CSP — [`csp.md`](csp.md); token lifecycle — [`token_lifecycle.md`](token_lifecycle.md).

**Назначение:** зафиксировать границу доверия между Rust shell и Next.js upstream в Stage 2B. Next.js — trusted для content markup и untrusted для executable content; upstream получает read-only identity context и form-scoped render context. Компрометация Next.js не должна давать возможность выполнять мутации от имени пользователя.

## 1. Контексты

### `UpstreamContext` — read-only data plane

```text
UpstreamContext {
  aud: "web-upstream",
  iss: shell,
  sub: user_id,
  session_id: ...,
  roles: [...],
  route_scope: "feed" | "profile" | ...,
  mode: "read",
  exp: now + <=30s
}
```

- Подписывается shell-ключом (KMS-backed ring, `kid`, active/retiring, overlap ≥ TTL + 60 s).
- Next.js читает public ring из `/_internal/keys/upstream` (loopback/mTLS) или KMS; cache ≤60 s; unknown `kid` — refetch; revoked `kid` — reject.
- `UpstreamContext` разрешает только `GET`/`HEAD`/`OPTIONS` к `/_internal/upstream/*` в пределах `route_scope`.
- Любой mutating method с `UpstreamContext` отклоняется shell до `flora-api`; мутации идут только через shell.
- Токены, refresh, cookies, CSRF session token в контекст не входят.

### `RenderContext` — form-scoped render plane

```text
RenderContext {
  aud: "web-render",
  route_scope: ...,
  request_id: ...,
  form_token: { value, form_id, route_scope, exp: now + <=30m default / <=60m Gov long-form, single_use: true } | absent,  // value — standalone signed token; outer exp only bounds render call
  exp: now + <=60s
}
```

- Передаётся как `X-Flora-Render-Context`; подписывается shell-ключом.
- `form_token` выдаётся только для конкретной no-JS формы (route + form id), single-use, TTL 30 min default / 60 min Gov long-form; bound to session/route/form/account/origin; anonymous Gov/public — `session_id=none`/`account_id=none` (binding = route/form/origin/exp); `RenderContext` TTL remains ≤60 s; clock skew ±60 s.
- `form_token.value` — standalone signed token (`aud=web-form`); его TTL независим от TTL `RenderContext` (envelope только ограничивает render call). Shell валидирует подпись/aud/exp/session/form на POST.
- Single-use enforced by shell `ReplayStore` (Redis `SET NX PX`; in-memory — dev/single-node only); consumed-token marker TTL = token TTL; store unavailable — fail closed (503 form / 401 bridge).
- Replay within 10 min returns cached result; idempotency record — `submission_id` + status + response digest (no response body), TTL = 10 min replay window; in-flight duplicate — 409 + `Retry-After`; completed duplicate — cached result/303; after idempotency window — 403 (`Forbidden`); expiry re-renders form with new token; `form_token` hash — `Idempotency-Key`.
- `__Host-flora_csrf` остаётся session-bound double-submit токеном shell и **не передаётся** в Next.js.
- Next.js не ставит cookies, CSP, CSRF; не ходит в `flora-api` напрямую.

## 2. Header hygiene

Shell на пути browser → upstream:

1. Удаляет входящие `X-Flora-Render-Context`, `X-Flora-Upstream-Context`, `Authorization`, `Cookie`, `Set-Cookie`, `Host`-производные, `Forwarded`, `X-Forwarded-*` от клиента.
2. Проверяет `Host` по allowlist; `Origin`/`Sec-Fetch-Site` — на мутациях.
3. Ставит собственные подписанные контексты.
4. Проксирует только allowlisted public paths; `/_internal/*` снаружи не маршрутизируется.

Next.js:

- Отклоняет запрос без валидного shell-контекста.
- Игнорирует любые входящие копии контекстов от клиента.
- Не принимает `Authorization`/cookies как identity.

## 3. HTML trust

Shell применяет allowlist streaming rewriter к upstream HTML:

- Разрешены: базовые текстовые/структурные теги, формы, ссылки, изображения с allowlisted scheme.
- Удаляются/отклоняются: `script`, `style`, `iframe`, `object`, `embed`, `base`, `meta[http-equiv=refresh]`, `link[rel=preload/prefetch]`, `on*` attributes, inline `style`, `srcdoc`, `javascript:`/`data:` для user content.
- `Set-Cookie`, upstream `CSP`, `Location` — strip или validate redirect allowlist.
- Внешние ссылки — `rel=noreferrer`; `form-action 'self'`; CSP shell применяется после rewrite.
- Санитайзер обязан пройти corpus: mXSS, SVG/MathML namespace confusion, encoded attributes, mutation XSS, malformed nesting. Bypass — release blocker.
- Fail mode: malformed/unsupported upstream HTML or rewriter error → shell fail closed (503/maintenance); raw pass-through запрещён.
- Kill switch: per-route `upstream_enabled=false` + global disable; shell serves 503/maintenance; committed Rust routes unaffected; after W7a production closure / W7c no rollback to Next.js auth edge; revoke upstream key ring/rotate signing key on incident.

## 4. Residual Tier 3

После `W7c` Next.js может остаться upstream только для Tier 3 (маршруты вне инвентаря на cutover); Tier 2 non-chat — в 0-TS DoD ([`ADR-29`](../adr/adr_29_client_end_state.md)). Read-only `UpstreamContext` и form-scoped CSRF уменьшают blast radius, но компрометация Next.js остаётся auth-edge incident. Для residual маршрутов требуется:

- signed residual-risk acceptance (security + web + product);
- per-route read scope allowlist;
- compromised-upstream test в CI;
- план миграции или изоляции до снятия residual.

## 5. Тесты

- `UpstreamContext`: wrong `aud`/signature/exp, route scope escape, mutating method → 403/405.
- `RenderContext`: form token completed replay within 10 min → cached result/303; in-flight → 409 + `Retry-After`; after idempotency window → 403 (`Forbidden`, `409` только in-flight); wrong form id/route/expired/missing → 403; anonymous Gov long-form double submit at 1/11/59 min.
- Header injection: client-supplied `X-Flora-*`, `Authorization`, `Cookie` не доходят до Next.js.
- HTML corpus: script/inline handler/meta refresh/link preload/encoded payloads/mXSS.
- Upstream `Set-Cookie`/`CSP`/`Location` strip; redirect allowlist.
- Compromised-upstream fixture: попытка мутации и data exfiltration за пределами scope.
- Form token: expired, replay, double submit, long-form; ReplayStore unavailable; multi-instance/restart.
- Upstream kill switch: per-route/global disable; fail-closed rewriter; no raw pass-through.
- No direct `Next.js → flora-api`; probe.

## 6. Non-goals

- Не вводит второй auth edge.
- Не даёт Next.js доступ к токенам/refresh/CSRF session token.
- Не разрешает mutation proxying через upstream.

## 7. P0-D10/P0-D11 — принятые решения (2026-11-22, content; named sign-off pending)

- **P0-D10 — mitigate.** State-changing формы рендерит shell по shell-owned `FormSchema`; Next.js upstream остаётся read-only. Hidden `form_token`/CSRF и точный field set проверяются до submit; compromised upstream, меняющий поля/`action`/`method`/`enctype`, получает `403`. Accept residual не выбран. Evidence: `no_js_form::{verify_rendered_forms, verify_submission_request}`, тесты `compromised_upstream_mutations_are_rejected`, `submission_rejects_unknown_duplicate_missing_and_hidden_mutation`.
- **P0-D11 — `403` после окна идемпотентности.** `409` остаётся только для in-flight. Причина: результат хранится в окне идемпотентности, а consumed-marker живёт до истечения токена; `409` после окна не даёт retry-пути. **Реализовано (agent, 2026-11-22):** `DEFAULT_AFTER_WINDOW_POLICY = AfterWindowPolicy::Forbidden`; явный `Conflict` доступен только через `FormSubmissionGate::with_after_window_policy`. Evidence: тесты `after_window_default_is_forbidden`, `default_gate_forbids_after_the_idempotency_window`, `gate_reports_after_window_for_both_policies`; live form-route wiring — residual.
- **Anonymous no-JS rate-limit.** Per-IP + per-route fixed window в `ReplayStore` (fail closed) + honeypot/min-fill-time. Стартовое предложение — 10/min и 100/day на IP+route; лимиты операционные, задаёт security owner. **Реализовано (agent, 2026-11-22):** `form_rate_limit::FormRateLimiter` (ключи `rate:` с окнами minute/day, `Allow` / `Limited { retry_after_seconds }` / `Unavailable`; `Unavailable` → `503`, мутация не выполняется), `no_js_form::FORM_HONEYPOT_FIELD` (`__flora_website` ожидается пустым, иначе `403`) и `verify_submission_timing` (min-fill 3 s из `VerifiedFormToken.iat`, операционный параметр `ShellPolicy::form_min_fill_seconds`). Evidence: тесты `minute_limit_rejects_the_eleventh_attempt`, `day_limit_rejects_the_101st_attempt`, `store_failure_is_unavailable_and_never_allow`, `increments_keep_the_first_ttl_and_reset_after_expiry`, `honeypot_and_min_fill_time_reject_bots`; route wiring — residual.
- **Cache-политика.** Страницы с `form_token` — `no-store` + `Vary: Cookie`; data-plane ответы — `private, no-store` + `Vary: Cookie` (без изменений).
- **Owner/date:** security owner + web owner — `<fill>`; `<fill>`.

## 8. Data-plane service identity (P4-1b/P6-1, решение 2026-11-22)

Next.js → shell `/_internal/upstream/*` использует отдельный service identity: `aud=shell-upstream`, `iss=nextjs:<app>`, EdDSA, `kid` ring — shell; TTL — тот же кап, что у service JWT (`SERVICE_JWT_TTL_SECONDS`; число здесь не дублируется); loopback/mTLS. Endpoint отвергает browser cookies/`Origin` и path вне route scope. `aud=flora-api-internal` не переиспользуется (confused deputy). Owner: security owner + web owner — `<fill>`; date — `<fill>`. Реализация — P4-1b/P6-1, не P4 exit.
