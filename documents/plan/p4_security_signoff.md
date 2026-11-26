# P4 security sign-off dossier

**Статус:** подготовлен 2026-11-22; подписи — human-only. Scope: P4-2a/P4-2b/P4-3/P4-4 в объёме agent-implemented surfaces. Dossier не объявляет P4 exit и не заменяет security review.

**Owner:** security reviewer (подпись); web lead / media owner (evidence owners).

**2026-11-26 (user directive):** signature components are waived (signatures not required, 2026-11-22); this dossier remains the evidence record and is reviewed by the operator at release/W7c re-entry. Register: [`human_gates_closure.md`](human_gates_closure.md).

## 1. Evidence

| Пункт | Evidence | Статус |
| --- | --- | --- |
| P4-2a shell/auth edge | `flora-shell`: `ShellPolicy`, `__Host-` cookies, CSRF double-submit, CSP baseline, header hygiene, listener partition, epoch-check re-home, `UpstreamContext` ring; thin binaries `social-web-server`/`gov-web-server` с `--check`; wave P4-2a | green (agent) |
| P4-2b service identity | `libs/service_auth` (strict ring, `probe_status` 403/404), `flora-api::service_guard` (fail-closed старт), listener partition, live smoke P4-4 host | green (agent) |
| P4-2b ReplayStore/form token/bridge ticket | `flora-shell`: atomic consume, fail-closed, TTL/свип, binding, single-use, idempotency, after-window default `403`; Redis adapter под `FLORA_REPLAY_REDIS_URL` | green (agent); Redis HA — red/infra |
| P4-2b degradation matrix/runbook | [`shell_degradation.md`](../security/shell_degradation.md): service JWT, ReplayStore, form token, bridge ticket, kill switch, rewriter, internal routes; `detect → contain → recover → verify` | green |
| P4-3 upstream trust | `upstream_html` (allowlist rewriter на `ammonia`/html5ever, fail-closed `verify_sanitized`), `upstream_response` (strip `Set-Cookie`/CSP/cache, redirect allowlist), `kill_switch`, `data_plane` (`private, no-store` + `Vary: Cookie`), `no_js_form`; mXSS/compromised-upstream corpus | green (agent); cutover — red/deployment |
| P4-4 media signing/access | `media-signing-contracts` 11+2; `flora-content` 46; `flora-messaging` 78; owner-prefix dispatch/access/batch/routes/byte policy/conditional requests в `flora-social` 29; `flora-api` 62 (partition) | green (agent); media-origin/KMS — red/human |
| P4-4 SSE | `flora-shell::sse`: frame id/event/retry/data, event-name injection, per-user cursors, eviction by events/bytes, oversize reject, live/replay/resync, caps per user/IP, Redis bus | green (agent); ≥1k — red/`server-ref` |
| Cross-cutting gates | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` 2366 passed / 0 failed / 7 ignored; `npm run ci`; schema check/generate; validator 73/14; `cargo deny check`; purity 3/59/0 | green |

Точные прогоны и даты — [`implementation_plan.md`](implementation_plan.md) § Execution log (waves P4-2a…P4-4 media conditional) и `budgets.md`.

## 2. Предлагаемые security-позиции

Подпись означает согласие с позицией либо записанный отказ с альтернативой.

| # | Вопрос | Предлагаемая позиция | Кто решает |
| --- | --- | --- | --- |
| 1 | ETag строится из `media_id` + длины байтов, без `sig`/`uid`/`exp` | Принять: ETag не раскрывает capability; представление immutable per `media_id`; при переходе на object storage, если байты смогут меняться без смены длины, добавить content hash до смены формата | security + media |
| 2 | Signed URL — bearer-capability; `uid` — claim о владельце, не привязка к получателю | Принять per [`ADR-10`](../adr/adr_10_web_isolation.md) и [`signed_urls.md`](../media/signed_urls.md) §1/§2; TTL-капы user/public; media-cookie нет; refresh-on-403 только явный | security + web |
| 3 | Media-byte route только на shell surface за service guard; native/browser — 404 | Принять: capability проверяется до байтов, `Set-Cookie` не ставится, query не логируется; native-путь не публикует байты | security |
| 4 | Native sign 60/min, internal 600/min — провизорные операционные лимиты | Принять как операционные, не SLO; значения проверяются в `server-ref` и могут быть изменены деплоем | security + infrastructure |
| 5 | SSE caps per-user/IP в процессе; курсор при multi-instance через Redis; bus failure → resync | Принять; потеря bus-состояния деградирует в resync, не в тихую потерю событий; Redis HA — отдельный residual | security + infrastructure |
| 6 | Upstream rewriter владеет фрагментом, shell — скелетом; неизвестный выход — fail closed | Принять: raw pass-through структурно невозможен, `<head>`/`meta`/`link` upstream не проксируются | security |
| 7 | Страницы с form token/snapshot — `no-store` + `Vary: Cookie` | Принять: токен и пользовательские данные не попадают в shared cache | security + web |
| 8 | After-window `403` по умолчанию; anonymous rate-limit fail closed; honeypot/min-fill | Принять per [`web_upstream_trust.md`](../security/web_upstream_trust.md) §7; live form route wiring — отдельный residual | security + web |
| 9 | Kill switch per-route/global; maintenance без `Retry-After`; upstream не вызывается | Принять: отказ не зависит от доступности upstream | security |
| 10 | Next.js cutover не включён; Next.js остаётся production edge | Подпись покрывает только реализованные поверхности; условие P4 exit «Next.js upstream без cookies/CSP/CSRF» остаётся red до deployment-решения (P4-1b/P6-1) | security + web |
| 11 | CSP/COEP матрица на реальных браузерах не прогонялась | Принять как residual до P5-2/P5-4 per-browser matrix; текущая CSP — baseline, не финальная | security + web |

## 3. Residuals, блокирующие P4 exit

| Пункт | Owner | До какого гейта | Статус |
| --- | --- | --- | --- |
| Media-origin provisioning (DNS/TLS/`media.flora-s.net`/origin allowlist/ring endpoint) | web + infrastructure | P4-4 closure | red, owner/date — `<fill>` |
| Redis HA provisioning (managed Redis 7, TLS/auth, `noeviction`) | infrastructure + security | P4-2b closure | red, owner/date — `<fill>` |
| KMS-backed `kid` distribution/rotation/overlap | infrastructure + security | P4-4 closure | red, owner/date — `<fill>` |
| `server-ref`: hop/SSR/SSE ≥1k, live p95 | perf/CI + infrastructure | P4 exit | red, owner/date — `<fill>` |
| Next.js front-door cutover и production-включение | deployment + web | P4-1b/P6-1 | red, решение — `<fill>` |
| Shell media sign client (DTO placement) | architect + web | media UI/P5-1 | `<fill>`; options — §6 |
| Live form route wiring (rate-limit/honeypot/min-fill до execute) | web | P4-1b | red |
| Per-browser CSP/COEP matrix | web + security | P5-2/P5-4 | agent evidence green (P5-2: Chromium/Firefox/WebKit, TT enforced 3/3, `style-src-attr` blocked, COEP n/a pilot; WebKit keyboard residual accepted for G1 2026-11-22, residual G1-R3) — [`p5_g1_evidence.md`](p5_g1_evidence.md); security acceptance pending |

## 4. Подписи

**Waived by user decision 2026-11-22 — signatures not required.** Dossier остаётся evidence; P4 exit по-прежнему не объявляется, пока red-residuals §3 не закрыты.

| Пункт | Security reviewer | Owner | Дата | Статус |
| --- | --- | --- | --- | --- |
| P4-2a shell/auth edge | — | — | — | waived (user 2026-11-22) |
| P4-2b service identity/replay/form token | — | — | — | waived (user 2026-11-22) |
| P4-3 upstream trust/no-JS | — | — | — | waived (user 2026-11-22) |
| P4-4 media/SSE | — | — | — | waived (user 2026-11-22) |
| P4 exit (aggregate, после residuals) | — | — | — | pending (residuals §3) |

Имена и даты не заполняются агентом. Подпись `signed_urls.md` (media owner + security owner) фиксируется отдельно в [`w0a_decision_record.md`](w0a_decision_record.md) §5.

## 5. Условия подписи

- Гейты перепрогнаны на подписываемом дереве: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run ci`, schema check/generate, validator, `cargo deny check`, purity, doc-lint.
- Residuals §3 имеют owner/date или явное принятие с записью в residual registry; молчаливых residual нет.
- Нет открытых P1/P2 в реализованных поверхностях P4.
- Подпись не покрывает P5-1/P4-1b и production cutover; они гейтятся отдельно.

## 6. Решение по shell media sign client

DTO `MediaSignRequest`/`MediaSignResponse` принадлежит `media-signing-contracts` (`module-contracts`); `flora-shell` — `apps-shared`, ребра к `module-contracts` нет.

| Вариант | Что означает | Цена/риск |
| --- | --- | --- |
| A. Generated contract copy | Codegen из `media-signing-contracts` в `apps/_shared/server/schema` с drift-check | Новый generated-артефакт и owner контракта; нет ручного зеркала |
| B. Разрешённое ребро `apps-shared → module-contracts` | Импорт DTO напрямую | Ломает правило «Apps не импортируют modules мимо contracts слоя»; требует ADR/исключения |
| C. Клиент в host (`flora-api`/composition) | Shell ходит через узкий host-порт | Дублирует транспорт; host не должен содержать business logic |
| D. Defer | Shell не подписывает media до P4-1b/P5-1 | Media UI/SSR остаётся residual; текущие routes работают без shell-клиента |

Рекомендация агента: **A** — generated copy с drift-check, owner артефакта web + media; вариант B — только отдельным ADR.
