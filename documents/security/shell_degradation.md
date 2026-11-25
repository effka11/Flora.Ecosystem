# Shell degradation matrix и runbook — P4-2b/P4-3/P4-4

**Статус:** draft, agent-part. Реализовано кодом P4-2b (`apps/_shared/server`): service JWT, `ReplayStore`, `form_token`, `bridge_ticket`; P4-3 (`upstream_html`, `upstream_response`, `kill_switch`, `data_plane`, `no_js_form`); P4-3 live: `front_door` монтирует rewriter/kill switch/response hygiene в `public_router` fallback за env-конфигом (`SHELL_FRONT_DOOR_*`, по умолчанию выключено); P4-4 host: [service identity rules](../../libs/service_auth/README.md) вынесены в `libs/service_auth`, guard смонтирован на `flora-api` internal routes, listener/route partition (`Api:NativeListen`); **P0-D11 (2026-11-22):** after-window `403`, `rate:`-счётчики, `FormRateLimiter`, honeypot/min-fill-time. Redis HA provisioning, KMS key distribution, SLO/пороги и security sign-off — human/infra residual в конце плана; числа здесь не выдумываются, бюджеты — только [`documents/perf/budgets.md`](../perf/budgets.md).

**Назначение:** зафиксировать поведение контрольной плоскости shell при отказах и порядок действий дежурного. Общий принцип один: **fail closed** — если зависимость недоступна, мутация не выполняется, одноразовый токен не принимается, а пользователь получает явный отказ, а не тихий обход.

## 1. Инварианты деградации

1. `ReplayStore` недоступен → `form_token` не принимается (`503`), `bridge_ticket` не обменивается (`401`). Fallback в память процесса для production запрещён.
2. Подпись/`aud`/`exp`/binding не сходятся → `403` для формы, `401` для bridge. Повторная попытка с тем же токеном не исполняет мутацию.
3. In-flight дубль → `409` + `Retry-After`; результат не подменяется «пустым успехом».
4. Service JWT от не-shell вызывающего → `403`; неизвестный/отозванный `kid` → `404`. `flora-api` не подтверждает наличие ключей.
5. KMS/подпись недоступны → shell не выдаёт контексты и service-токены; исходящий hop завершается `502`, а не анонимным запросом.
6. Upstream kill switch (P4-3) выключен per-route/глобально → `503`/maintenance; raw pass-through запрещён. Rewriter не отдаёт непроверенный фрагмент: ошибка/неподдерживаемый HTML → `503`.
7. Anonymous form rate-limit store недоступен → `503`, мутация не выполняется; превышение окна → `429` + `Retry-After`; honeypot/min-fill-time → `403`. Лимитер не пропускает запрос «на всякий случай».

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
| `form_token` | Дубль после окна идемпотентности | **`403` (P0-D11, 2026-11-22)**: `DEFAULT_AFTER_WINDOW_POLICY = Forbidden`; `409` — только in-flight | `AfterWindowPolicy`, тесты `after_window_default_is_forbidden`, `default_gate_forbids_after_the_idempotency_window`, `gate_reports_after_window_for_both_policies` | — |
| `form_token` | Два параллельных submit | Ровно один `Proceed`; остальные — `409`/после окна | тест `parallel_submissions_execute_exactly_once` | — |
| `form_token` | Страница с токеном | `Cache-Control: no-store`, `Vary: Cookie` | `apply_form_page_headers`, тест `form_pages_are_not_cacheable` | — |
| Anonymous rate-limit | `ReplayStore` (`rate:`) недоступен | `503`, мутация не выполняется (`FormRateDecision::Unavailable`) | `form_rate_limit::FormRateLimiter::check`, тест `store_failure_is_unavailable_and_never_allow` | Redis HA — infrastructure |
| Anonymous rate-limit | Превышено окно minute/day | `429` + `Retry-After` (секунды до границы окна), мутация не выполняется | `FormRateDecision::Limited`, `retry_after_seconds()`; тесты `minute_limit_rejects_the_eleventh_attempt`, `day_limit_rejects_the_101st_attempt`, `retry_after_follows_the_window_boundary`, `ips_routes_and_windows_are_isolated` | Лимиты 10/min и 100/day — операционные |
| Anonymous rate-limit | Счётчик истёк/новое окно | Счёт начинается с 1; ключи `rate:` хешируют IP+route+window | `ReplayStore::increment_with_ttl` (`INCR`+`PEXPIRE`), тесты `increments_keep_the_first_ttl_and_reset_after_expiry`, `rate_counters_are_isolated_per_key_and_store`, `redis_adapter_is_shared_and_atomic_when_configured` | Redis adapter — dev Redis или infra |
| Anonymous rate-limit | Honeypot заполнен / submit быстрее min-fill-time | `403`, мутация не выполняется | `no_js_form::{FORM_HONEYPOT_FIELD, verify_submission_timing}`; тесты `honeypot_and_min_fill_time_reject_bots`, `submission_happy_path_returns_declared_values` | Live form-route wiring — residual; min-fill — операционный |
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
| SSE bus (Redis) | Redis недоступен | `publish` возвращает `SseBusError::Unavailable` → upstream-поток закрывается с одним `resync`, клиент переподключается; relay ретраит с backoff 500 ms → 30 s, каждый (re)connect публикует cursored `resync` на локальный subject; локальное окно не выдаёт себя за shared | `sse::{SseBus, SseHub::attach_bus_live}`, `run::build_sse_hub`; тесты `the_bus_recovers_history_after_a_secondary_instance_starts`, `a_short_bus_window_forces_resync`, `a_relay_gap_publishes_a_cursored_resync_for_local_subjects`, `redis_bus_is_shared_when_configured` (под `FLORA_SSE_REDIS_URL`) | Redis HA — infrastructure; live-Redis E2E — infra/human |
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
4. **Verify:** тесты `gate_consumes_once_and_replays_completed_results`, `gate_reports_after_window_for_both_policies`, `default_gate_forbids_after_the_idempotency_window`.

### 3.5 Anonymous form rate-limit/honeypot

1. **Detect:** всплеск `429`/`503` на anonymous no-JS submit; ошибки `replay store unavailable` в логах (в логах только хеши ключей).
2. **Contain:** не поднимать лимиты и не отключать honeypot/min-fill-time без решения security; `503` означает недоступность счётчика, а не «пропустить».
3. **Recover:** восстановить `ReplayStore`/Redis; окно сбросится по TTL `rate:`-ключа; проверить, что легитимный no-JS long-form (TTL токена 60 min) не упирается в minute-окно.
4. **Verify:** `cargo test -p flora-shell form_rate_limit`, `cargo test -p flora-shell no_js_form`, `cargo test -p flora-shell replay_store` (по одному фильтру) и `FLORA_REPLAY_REDIS_URL=… cargo test -p flora-shell redis_adapter`.

### 3.6 Upstream kill switch (P4-3)

1. **Detect:** ошибки rewriter/upstream, подозрение на компрометацию Next.js.
2. **Contain:** `UpstreamGate::set_route_enabled(route, false)` для повреждённого маршрута или `disable_all()` глобально; shell отдаёт `503`/maintenance, upstream не вызывается. В `front_door` гейт стоит до fetch; route id — allowlist-префикс без ведущего `/` (`blog` для `/blog`, `public` для `/`).
3. **Recover:** `rotate` нового `kid` и `revoke` скомпрометированного в `UpstreamKeyRing`, затем `set_route_enabled(route, true)`/`enable_all()`; upstream возвращается только через allowlist rewriter. Front door включается/выключается только `SHELL_FRONT_DOOR_UPSTREAM`/`SHELL_FRONT_DOOR_ROUTES`; без них fallback не смонтирован.
4. **Verify:** `cargo test -p flora-shell kill_switch upstream_html upstream_response front_door` — fail-closed fixtures P4-3 и front-door e2e.

### 3.7 SSE bus/live relay недоступен

1. **Detect:** `/api/events`-потоки чаще обычного закрываются с `resync`; upstream-подписка завершается; ошибки `sse bus unavailable: …` (Redis kind, без URL/секретов).
2. **Contain:** не отключать shared bus в multi-instance production: in-memory hub вернёт расходящиеся cursor между инстансами. Клиенты остаются на `resync`-бюджете, `Last-Event-ID` не сбрасывается; SSE несёт только сигналы, plaintext не течёт.
3. **Recover:** поднять Redis. Relay ретраит с backoff 500 ms → 30 s и на каждом (re)connect публикует cursored `resync` на локальный subject. Ошибка `PUBLISH` при уже записанном окне кадр не теряет: он остаётся в replay и выдаётся на следующем reconnect/`Last-Event-ID`.
4. **Verify:** `cargo test -p flora-shell sse`; `FLORA_SSE_REDIS_URL=… cargo test -p flora-shell redis_bus_is_shared`; `bridge_e2e --scenarios realtime`.

## 4. Остатки (human/infra)

- **Redis HA provisioning** (infrastructure + security) — entry gate P4-2b, не выполнено; in-memory adapter остаётся dev/single-node. **Целевая топология (2026-11-22, content):** managed Redis 7 с HA (Sentinel/Cluster), TLS + auth, `maxmemory-policy noeviction` (fail closed вместо эвикции replay-маркеров), keyspace map `bridge:`/`form:`/`rate:`; owner infrastructure + security — `<fill>`/`<fill>`.
- **SLO/пороги/алерты** — только после записи владельцем; этот документ их не задаёт.
- **KMS key distribution** и целевой `kid` ring — infrastructure/security; scaffold подписывает in-process ключом. **Целевая топология (2026-11-22, content):** KMS-backed Ed25519, active/retiring `kid`, overlap ≥ TTL + 60 s, private key не покидает KMS; shell и media-модули используют `TokenSigner`-шов; owner infrastructure + security — `<fill>`/`<fill>`.
- **P0-D10** (form trust model) и **P0-D11** (after-window status, anonymous rate-limit) — **решения 2026-11-22 (content; named sign-off pending), реализованы (agent):** P0-D10 — mitigate (shell-owned `FormSchema`, field allowlist, compromised-upstream `403`); P0-D11 — `DEFAULT_AFTER_WINDOW_POLICY = Forbidden` (`409` только in-flight), `FormRateLimiter` + `rate:`-счётчики + honeypot/min-fill-time. Детали — [`web_upstream_trust.md`](web_upstream_trust.md) §7.
- **Upstream cutover и data plane** — rewriter/kill switch/response hygiene смонтированы в `public_router` fallback через `front_door` за `SHELL_FRONT_DOOR_*`; сам Next.js front-door cutover и `/_internal/upstream/*` data plane (Bearer/session для Next.js) не включались — deployment decision / P4-1b/P6-1. Stream-режим и p95 CPU — `server-ref` по [`budgets.md`](../perf/budgets.md).
- **SSE route/upstream transport** — **реализовано (agent part, 2026-11-25, P6-2k):** shell `GET /api/events` (same-origin cookie или bridge token messaging origin, CORS без credentials; `Last-Event-ID` → replay 256 событий / 256 KB либо один `resync`; caps 4/user, 32/IP; отдельный connect rate; стрим ≤300 s и ≤ access-exp), upstream `/api/auth/signals/stream` с incremental UTF-8/SSE парсером и одной подпиской на сессию (refcount/cancel; `resync` на реконнекте, потому что upstream не несёт cursor). **Multi-instance live relay — реализовано (agent part, 2026-11-25, P6-2l):** `FLORA_SSE_REDIS_URL` включает shared cursor/replay + pub/sub (`PUBLISH`/`SUBSCRIBE {prefix}:sse:live`), собственный echo отбрасывается по `origin`, gap/(re)connect → cursored `resync` на локальный subject; без переменной — прежний single-instance путь. **Остаётся:** Redis HA, live-Redis E2E и p95 reconnect / ≥1k concurrent (`server-ref`, [`budgets.md`](../perf/budgets.md)); feed-edge (у upstream нет feed-сигнала) — следующий срез.
- **Notification inbox data plane и live refresh** — **реализовано (agent part, 2026-11-25, P6-2m):** `GET /notifications` — SSR-only страница (без hydration payload и wasm-loader), строки и счётчик читаются из `GET /api/auth/notifications` + `unread-count` server-side Bearer'ом, `private, no-store`; `GET /api/notifications` — same-origin refresh (`403` чужой `Sec-Fetch-Site`, `429` + `Retry-After`, `no-store`, без CORS), `401` удаляет сессию; сбой upstream — локализованная retry-страница `503`, не пустой inbox. Live-скрипт слушает `/api/events` (`notification`/`notification_removed`/`resync`), перезапрашивает refresh и перерисовывает строки через `createElement`/`textContent` (Trusted Types), `401` уводит на `/login`. **Остаётся:** реальные upstream данные в staging, per-route p95/TTFB, `/api/auth/signals/stream` multi-instance и feed-edge.
- **Media signing/access (P4-4)** — контракт URL/claims реализован (`media-signing-contracts::url`); **решение 2026-11-22:** owner-префикс `cnt_`/`msg_` + kind-резолвер внутри media-owning module, registry/новый формат id не вводятся; media origin — один `media.flora-s.net` (topology — [`signed_urls.md`](../media/signed_urls.md) §1/§1.1). **Реализовано (agent part, 2026-11-22):** kind-резолвер в `flora-content` (post image/video/poster, user/community avatar; user avatars — через Users-порт, без чужой БД) и `flora-messaging` (image/voice/video, peer+group); per-module signer/access (`scope=user` ≤ 300 s, `scope=public` ≤ 3600 s, private→public `403`, `uid` из metadata), batch sign без N+1 и без пустых URL; `POST /_internal/media/sign`(+batch) и media-byte route — только shell surface за `require_service_identity`, native `POST /media/sign` — только native surface (Bearer + rate-limit); byte route проверяет `kid`/`sig`/`exp` до отдачи, отдаёт allowlist inline / остальное attachment, `nosniff`/`no-referrer`/`CORP`/CSP sandbox, без cookies и `Set-Cookie`, single-range 206/416. **Остаётся (не начато):** media-origin provisioning (DNS/TLS/origin allowlist, `/internal/media/keys`, combined ring) — human/infra; KMS adapter и `kid` distribution/rotation; `ETag`/`If-Range`/`If-None-Match`; ready-video poster через prefix-only id; native batch; batch p95/live N+1; media UI/SSR wiring и refresh-on-403.
- **Bridge token** (`aud=messaging`) и exchange endpoint (CORS/`postMessage`) — P6-2/W7b2a2; здесь только одноразовый ticket.
- **Anonymous no-JS rate-limit** — решение 2026-11-22: per-IP + per-route fixed window в `ReplayStore` (fail closed) + honeypot/min-fill-time; стартовые лимиты 10/min и 100/day на IP+route (операционные). **Реализовано:** `form_rate_limit`, `ReplayStore::increment_with_ttl`, `FORM_HONEYPOT_FIELD`, `verify_submission_timing`; live form route не смонтирован — wiring residual (P4-1b/route-mount); Redis HA и observability — infra.
- **Security review** P4-2a/P4-2b/P4-3 — human в конце плана.

## 5. Ссылки

- [`web_upstream_trust.md`](web_upstream_trust.md) — формы, replay-окно, статусная матрица.
- [`origin_bridge.md`](origin_bridge.md) — ticket/bridge token, fail closed.
- [`form_token_contract_draft.md`](form_token_contract_draft.md) — детерминированный порядок и тест-план P0-D11.
- [`token_lifecycle.md`](token_lifecycle.md) — один владелец refresh/access.
- [`budgets.md`](../perf/budgets.md) — ReplayStore/hop/SSR бюджеты и профили.
- [`../plan/implementation_plan.md`](../plan/implementation_plan.md) — P4-2b, P4-3, P6-2.
