# Shell degradation matrix и runbook — P4-2b/P4-3/P4-4

**Статус:** draft, agent-part. Реализовано кодом P4-2b (`apps/_shared/server`): service JWT, `ReplayStore`, `form_token`, `bridge_ticket`; P4-3 (`upstream_html`, `upstream_response`, `kill_switch`, `data_plane`, `no_js_form`); P4-3 live: `front_door` монтирует rewriter/kill switch/response hygiene в `public_router` fallback за env-конфигом (`SHELL_FRONT_DOOR_*`, по умолчанию выключено); P4-4 host: [service identity rules](../../libs/service-auth/README.md) вынесены в `libs/service-auth`, guard смонтирован на `flora-api` internal routes, listener/route partition (`Api:NativeListen`). Redis HA provisioning, KMS key distribution, SLO/пороги, P0-D10/P0-D11 и security sign-off — human/infra residual в конце плана; числа здесь не выдумываются, бюджеты — только [`documents/perf/budgets.md`](../perf/budgets.md).

**Назначение:** зафиксировать поведение контрольной плоскости shell при отказах и порядок действий дежурного. Общий принцип один: **fail closed** — если зависимость недоступна, мутация не выполняется, одноразовый токен не принимается, а пользователь получает явный отказ, а не тихий обход.

## 1. Инварианты деградации

1. `ReplayStore` недоступен → `form_token` не принимается (`503`), `bridge_ticket` не обменивается (`401`). Fallback в память процесса для production запрещён.
2. Подпись/`aud`/`exp`/binding не сходятся → `403` для формы, `401` для bridge. Повторная попытка с тем же токеном не исполняет мутацию.
3. In-flight дубль → `409` + `Retry-After`; результат не подменяется «пустым успехом».
4. Service JWT от не-shell вызывающего → `403`; неизвестный/отозванный `kid` → `404`. `flora-api` не подтверждает наличие ключей.
5. KMS/подпись недоступны → shell не выдаёт контексты и service-токены; исходящий hop завершается `502`, а не анонимным запросом.
6. Upstream kill switch (P4-3) выключен per-route/глобально → `503`/maintenance; raw pass-through запрещён. Rewriter не отдаёт непроверенный фрагмент: ошибка/неподдерживаемый HTML → `503`.

## 2. Матрица деградации

| Компонент | Отказ | Поведение shell | Код / доказательство | Остаток |
| --- | --- | --- | --- | --- |
| Service JWT (issuer) | KMS/seed недоступен | Токен не выпускается; shell→`flora-api` hop не выполняется (`502` на epoch-check), в upstream не уходит анонимный запрос | `service_jwt::ServiceTokenProvider`, `error!` → `UpstreamError::Unavailable` | KMS-адаптер (KMS `kid` ring) — target; scaffold подписывает `Ed25519Signer` |
| Service JWT (verifier) | Неизвестный/отозванный `kid` | `404` | `service_jwt::probe_status`, тест `non_shell_probe_is_forbidden_or_not_found`; guard смонтирован в `flora-api` (`service_guard`, за `Api:Internal:Enabled`), тест `shell_internal_unknown_kid_is_not_found` | Guard включается конфигом; ключи доставляет deployment (KMS — infra) |
| Service JWT (verifier) | Просрочен, чужая `aud`/`iss`, битая подпись, нет заголовка | `403` | там же | — |
| Service JWT (rotation) | Ротация ключа | Старый `kid` продолжает верифицировать (`overlap ≥ TTL + 60 s`), затем `revoke` | `SERVICE_JWT_OVERLAP_SECONDS`, тесты `provider_reissues_at_half_life_and_rotates_overlap` | Плановый `kid` ring — infra/security |
| ReplayStore | Redis недоступен | Form: `503`, мутация не выполняется; bridge: `401`, ticket не принимается | `FormGateError::status`, `BridgeTicketError::status`, тест `gate_fails_closed_when_the_store_is_unavailable` | HA/SLO/eviction policy — infrastructure + security |
| ReplayStore | Два shell-инстанса на in-memory адаптере | Single-use не гарантируется между инстансами; in-memory — только dev/single-node | тесты `separate_in_memory_stores_do_not_share_state`, `a_restart_drops_in_memory_markers` | Production multi-instance требует Redis adapter (infra) |
| ReplayStore | Процесс перезапущен | In-memory теряет маркеры; Redis сохраняет TTL | те же тесты | — |
| `form_token` | Истёк | `403`; страница перерендеривается с новым токеном | `FormTokenError::Expired`, `status()` | — |
| `form_token` | Чужой `form_id`/`route_scope`/origin/session/account | `403` | `FormTokenError::Binding`, тест `rejects_binding_ttl_skew_and_tampering` | — |
| `form_token` | Часы расходятся в пределах ~60 s | Токен принимается | `FORM_TOKEN_CLOCK_SKEW_SECONDS` | — |
| `form_token` | Дубль во время выполнения | `409` + `Retry-After` (остаток in-flight окна) | `FormAdmission::InFlight`, `retry_after_seconds()` | Длина in-flight окна — operational default, не контракт |
| `form_token` | Дубль после окна идемпотентности | `403` или `409` по `AfterWindowPolicy`; дефолт **provisional** до P0-D11 | `PROVISIONAL_AFTER_WINDOW_POLICY`, тест `after_window_default_is_provisional` | **P0-D11** |
| `form_token` | Два параллельных submit | Ровно один `Proceed`; остальные — `409`/после окна | тест `parallel_submissions_execute_exactly_once` | — |
| `form_token` | Страница с токеном | `Cache-Control: no-store`, `Vary: Cookie` | `apply_form_page_headers`, тест `form_pages_are_not_cacheable` | — |
| `bridge_ticket` | Просрочен/использован/неизвестен/чужой origin | `401`; ticket не обменивается | `BridgeTicketError`, тесты `issues_and_consumes_exactly_once`, `wrong_binding_and_expiry_leave_the_ticket_unconsumed` | Bridge token (`aud=messaging`) и exchange endpoint — P6-2/W7b2a2 |
| `bridge_ticket` | Store недоступен | `401` | `BridgeTicketError::Store` | — |
| Upstream kill switch | Per-route/глобальный off | `503`/maintenance, без raw pass-through; upstream не вызывается | `kill_switch::UpstreamGate`, `maintenance_response`; тесты `per_route_stop_does_not_touch_other_routes`, `stopped_upstream_is_never_called`, `maintenance_response_is_fail_closed_and_bounded`; wiring — `front_door`, тесты `kill_switch_stops_one_route_without_calling_the_upstream`, `global_kill_switch_stops_every_route` | Wiring живёт за `SHELL_FRONT_DOOR_*`; cutover — deployment decision |
| Upstream rewriter | Ошибка/неподдерживаемый HTML | Fail closed (`503`), raw pass-through запрещён | `upstream_html::rewrite_fragment`/`rewrite_body`, `verify_sanitized`; тесты `mxss_corpus_never_produces_executable_markup`, `verification_rejects_a_weakened_policy_output`, `rewriter_fails_closed_on_oversize_and_encoding`; wiring — `front_door`, тесты `public_page_is_rewritten_into_the_shell_skeleton`, `mxss_corpus_never_reaches_the_browser` | Streaming с backpressure и p95 CPU — `server-ref`/live |
| Upstream response | Upstream ставит cookie/CSP/редирект | `Set-Cookie`/CSP/cache strip; чужой `Location` — fail closed | `upstream_response::sanitize_upstream_response_headers`, `RedirectAllowlist`; тесты `strips_cookies_csp_cache_and_body_identity`, `disallowed_location_fails_closed`; wiring — `front_door`, тесты `upstream_cookies_csp_and_cache_are_stripped`, `allowlisted_upstream_redirect_is_forwarded`, `foreign_upstream_redirect_fails_closed` | — |
| Front-door upstream | Timeout/connection refused | `502` без деталей; upstream не подменяется анонимным ответом | `front_door::ReqwestFrontDoorUpstream`; тест `upstream_unavailable_is_a_generic_bad_gateway` | Cutover — deployment decision |
| Front-door body/type | Oversize/неподдерживаемый content-type | `503`/maintenance, raw pass-through запрещён | `front_door::FrontDoor::respond`; тест `oversize_and_unsupported_content_types_fail_closed` | Stream-режим — `server-ref` |
| Data-plane cache | Смешение пользователей в кеше | `private, no-store` + `Vary: Cookie` | `data_plane::apply_data_plane_headers`; тест `data_plane_headers_are_private_and_cookie_bound` | CDN-проба — live |
| `ClientCacheSnapshot` | Неизвестная версия/чужие данные | Snapshot отбрасывается, клиент фетчит | `data_plane::{parse_client_snapshot, snapshot_disposition}`; тесты `unsupported_version_is_discarded_before_decoding`, `every_fallback_renders_without_a_snapshot`, `schema_allowlist_rejects_extra_fields` | Сборка страницы — P4-1b |
| No-JS форма | Upstream меняет форму/поля | Мутация отклоняется (`403`), страница не проходит inspection | `no_js_form::{verify_rendered_forms, verify_submission_request}`; тесты `compromised_upstream_mutations_are_rejected`, `submission_rejects_unknown_duplicate_missing_and_hidden_mutation` | Видимый рендер/контролы — P4-1b |
| SSE cursor | Cursor вне окна/впереди/неизвестен | Один кадр `resync` (event id = текущий cursor), клиент перезапрашивает состояние | `sse::{SseHub::subscribe, ResyncReason}`; тесты `subscribe_reports_live_replay_and_resync`, `replay_window_evicts_by_events_and_bytes` | Окно/капы — [`budgets.md`](../perf/budgets.md); ≥1k concurrent — live |
| SSE bus (Redis) | Redis недоступен | Локальный буфер работает; другие инстансы отдают `resync` (мутаций нет, fail-closed не применим) | `sse::SseBus`, `SseBusError`; тесты `the_bus_recovers_history_after_a_secondary_instance_starts`, `a_short_bus_window_forces_resync` | Redis HA — infrastructure |
| `flora-api` internal routes | Вызов не-shell | `403` (нет/битый credential/чужая `aud`/`iss`/TTL), `404` (неизвестный `kid`) | `flora-api::service_guard::require_service_identity`, `probe_status`; тест `shell_internal_requires_the_service_identity` | Пустой `iss` allowlist или битый ring при `Api:Internal:Enabled=true` — ошибка старта |
| `flora-api` native listener | Запрос на `/_internal/*` | `404` даже с валидным service-токеном; CORS нет | `flora-api::listeners` (`forbid_internal_paths`), тесты `native_listener_has_no_internal_surface`, `internal_paths_never_reach_the_gateway` | — |

## 3. Runbook

Порядок общий: **detect → contain → recover → verify**. Порогов, таймаутов и алертов здесь нет — они в [`budgets.md`](../perf/budgets.md) и в инфраструктурных playbook; этот документ не дублирует числа.

### 3.1 ReplayStore/Redis недоступен

1. **Detect:** `503` на формах или `401` на bridge exchange при живом остальном shell; ошибки `replay store unavailable` в логах (ключи в логах — только хэши, секретов там нет).
2. **Contain:** не включать fallback на in-memory для production; не принимать токены повторно. Формы — maintenance/повторный рендер, bridge — re-auth messaging origin.
3. **Recover:** поднять Redis-инстанс (infrastructure-owned), проверить доступность из shell; повторные запросы с теми же токенами после восстановления ведут себя как обычно: consumed-маркеры живы, результат — cached/after-window.
4. **Verify:** `FLORA_REPLAY_REDIS_URL=… cargo test -p flora-shell replay_store` (адаптер на реальном Redis) + smoke формы и bridge exchange.

### 3.2 Подмена/компрометация service identity

1. **Detect:** `403`/`404` на internal routes от имени shell; всплеск `UnknownKid`.
2. **Contain:** `revoke` скомпрометированного `kid` (мгновенно, без ожидания overlap); плановая ротация — старый `kid` отзывается не раньше `overlap_deadline(rotated_at)` (`SERVICE_JWT_OVERLAP_SECONDS` = TTL + 60 s); в target — KMS-операция, в scaffold — `KeyRing::revoke`/`rotate`.
3. **Recover:** перезапуск shell с новым `kid`; старые service-токены не проходят (`404`), пользовательские сессии не затронуты.
4. **Verify:** `cargo test -p flora-shell service_jwt` + probe non-shell.

### 3.3 Form token: массовые отказы

1. **Detect:** рост `403` на submit при валидных сессиях; проверить `aud`, часы, совпадение `route_scope`/`origin`.
2. **Contain:** не ослаблять проверки; отдавать форму заново с новым токеном.
3. **Recover:** устранить причину (часы, прокси, неверный origin, истёкший TTL) и перерендерить форму.
4. **Verify:** тесты `form_token` (single-use/skew/binding) и `parallel_submissions_execute_exactly_once`.

### 3.4 In-flight «завис»

1. **Detect:** повторные `409` на один токен дольше in-flight окна.
2. **Contain:** клиент повторяет после `Retry-After`; новый токен — только новым рендером.
3. **Recover:** маркер истекает сам (TTL); после окна идемпотентности — `AfterWindowPolicy`.
4. **Verify:** тесты `gate_consumes_once_and_replays_completed_results`, `gate_reports_after_window_for_both_policies`.

### 3.5 Upstream kill switch (P4-3)

1. **Detect:** ошибки rewriter/upstream, подозрение на компрометацию Next.js.
2. **Contain:** `UpstreamGate::set_route_enabled(route, false)` для повреждённого маршрута или `disable_all()` глобально; shell отдаёт `503`/maintenance, upstream не вызывается. В `front_door` гейт стоит до fetch; route id — allowlist-префикс без ведущего `/` (`blog` для `/blog`, `public` для `/`).
3. **Recover:** `rotate` нового `kid` и `revoke` скомпрометированного в `UpstreamKeyRing`, затем `set_route_enabled(route, true)`/`enable_all()`; upstream возвращается только через allowlist rewriter. Front door включается/выключается только `SHELL_FRONT_DOOR_UPSTREAM`/`SHELL_FRONT_DOOR_ROUTES`; без них fallback не смонтирован.
4. **Verify:** `cargo test -p flora-shell kill_switch upstream_html upstream_response front_door` — fail-closed fixtures P4-3 и front-door e2e.

## 4. Остатки (human/infra)

- **Redis HA provisioning** (infrastructure + security) — entry gate P4-2b, не выполнено; in-memory adapter остаётся dev/single-node.
- **SLO/пороги/алерты** — только после записи владельцем; этот документ их не задаёт.
- **KMS key distribution** и целевой `kid` ring — infrastructure/security; scaffold подписывает in-process ключом.
- **P0-D10** (form trust model) и **P0-D11** (after-window status, anonymous rate-limit) — решения security + web; код содержит `AfterWindowPolicy` с provisional-дефолтом и `no_js_form` с mitigate-контрактом; выбор не фиксируется.
- **Upstream cutover и data plane** — rewriter/kill switch/response hygiene смонтированы в `public_router` fallback через `front_door` за `SHELL_FRONT_DOOR_*`; сам Next.js front-door cutover и `/_internal/upstream/*` data plane (Bearer/session для Next.js) не включались — deployment decision / P4-1b/P6-1. Stream-режим и p95 CPU — `server-ref` по [`budgets.md`](../perf/budgets.md).
- **SSE route/upstream transport** — `sse::SseHub` держит состояние и порты; браузерный маршрут, поток от `flora-api` и multi-instance trigger — live-stack. Капы и окно replay — [`budgets.md`](../perf/budgets.md); p95 reconnect и ≥1k concurrent не измерялись.
- **Media signing/access (P4-4)** — контракт URL/claims реализован (`media-signing-contracts::url`), но per-module signer/keys, `/_internal/media/sign`, native `/media/sign`, media-byte route и media origin не начаты: нет media-id registry (kind resolution) и listener split; provisioning — human/infra entry gate.
- **Bridge token** (`aud=messaging`) и exchange endpoint (CORS/`postMessage`) — P6-2/W7b2a2; здесь только одноразовый ticket.
- **Anonymous no-JS rate-limit** — P0-D11/security; механизм не выбран, лимиты не выдумывались.
- **Security review** P4-2a/P4-2b/P4-3 — human в конце плана.

## 5. Ссылки

- [`web-upstream-trust.md`](web-upstream-trust.md) — формы, replay-окно, статусная матрица.
- [`origin-bridge.md`](origin-bridge.md) — ticket/bridge token, fail closed.
- [`form-token-contract-draft.md`](form-token-contract-draft.md) — детерминированный порядок и тест-план P0-D11.
- [`token-lifecycle.md`](token-lifecycle.md) — один владелец refresh/access.
- [`budgets.md`](../perf/budgets.md) — ReplayStore/hop/SSR бюджеты и профили.
- [`../plan/implementation-plan.md`](../plan/implementation-plan.md) — P4-2b, P4-3, P6-2.
