# W0a decision record — 2026-11-12

**Статус:** W0a record: **product owner signed 2026-11-12; architect/security named confirmation pending** (agent review evidence только). **Дата фиксации:** 2026-11-12. Baseline measurements remain open until `baseline_capture.md` is filled; W0b entry checklist ниже. **Rev 21 (2026-11-14):** Mobile item 7 (Tauri/WebView host) superseded by [`ADR-22`](../adr/adr_22_platform_ui_substrates.md) — native Kotlin/Compose + Swift/SwiftUI + Rust core, FFI/bridge, no WebView/Tauri. Остальные items сохраняются; W0a record не переписывается, изменения — append-only.

**Нормативная база:** [`ADR-16`](../adr/adr_16_target_v14_stage1_product.md) rev 20 + errata ADR-00/08, [`ADR-20`](../adr/adr_20_pre_execution_closure.md), [`pre_execution_decisions.md`](pre_execution_decisions.md) §8, [`committed_routes.md`](committed_routes.md), [`next_architecture.md`](../../next_architecture.md) §0.3.

**Signers (обязательны):** architect + security owner + product owner.

## 1. Decisions

| # | Item | Decision | Owner | Evidence | Date |
| --- | --- | --- | --- | --- | --- |
| 1 | ADR-16 rev 20 + errata ADR-00/08 | ratified as record of product decision 2026-11-12; scope не пересматривается | architect | ADR diff + status-matrix | 2026-11-12 |
| 2 | ADR-20 gates | ratified with errata; gates unchanged | architect | ADR-20 + pre-execution-decisions | 2026-11-12 |
| 3 | W2d / chat | **committed by product decision 2026-11-12** — W2d domain-only (`flora-client-chat`, economy/personhood/frc-i); production Web `/messages` — Leptos UI + messaging origin W7b2a2; Mobile chat — native Kotlin/Swift UI + Rust core W9c2; no E2E keys on shell origin | Mobile lead + messaging owner + product owner | §0.6 + `committed_routes.md` | 2026-11-12 |
| 4 | Web Tier 1 | approved by product owner 2026-11-12; architect/security named sign-off pending | web lead | `committed_routes.md` §Tier 1 | 2026-11-12 |
| 5 | Gov Tier 1 | W8 start gate, not W0a | Gov lead | `committed_routes.md` §Gov | |
| 6 | Framework spike | Leptos primary (product preference) / Dioxus — только hard fail 2+ gates + explicit user decision | web lead | spike report + hard gates | |
| 7 | Mobile host/WebView spike | Tauri 2 Mobile primary / custom host fallback; один bridge contract + shared host-side dispatch; native bridge dispatch — `apps/mobile/host`; `flora-client-ffi` not UI path; loser removed; dual host in production forbidden | mobile lead | spike report + bridge conformance | 2026-11-12 |
| 8 | Native edge auth | listener/route partition: auth endpoints on shell-facing + native listeners; shell uses shell-facing, native uses native public; public Bearer + rate-limit | security owner | §9 + deployment probe | 2026-11-12 |
| 9 | Media signing owner | **per media-owning module:** `flora-content` — general media; `flora-messaging` — chat attachments; каждый владеет KMS key/`kid` ring/access check; shared `media-signing-contracts`; no cross-module delegation; media origin deployable — `infrastructure/media-origin`; `uid` — claim, not metadata check | media owner | pre-execution §5 + `signed_urls.md` §3 | 2026-11-12 |
| 10 | `FscpEpochCheck` + `W2a1s` | server DTO — `flora-messaging-contracts`; `fscp-core` validates primitives (`last_epoch`/`last_sequence`), `flora-messaging` maps; no `fscp-core → flora-messaging-contracts` edge | messaging owner + FSCP owner | §0.5/§8.3 + transition W2a1s | 2026-11-12 |
| 11 | Budget baseline | `baseline_capture.md` remains template: absolute gates not active; interim `baseline × 1.10`; W0a item 11 open until measured | perf owner | `budgets.md` + baseline report | pending |
| 12 | gRPC/protos + dual-run sunset | archive / contracts / sunset plan | architect | §9.1 + transition W0a | |
| 13 | Feature-matrix CI + auth suite | job + gate named | CI owner | transition §12 | |
| 14 | `apps/_shared` split | first W0b commit | host owner | pre-execution §7 | |
| 15 | W0a record | product owner signed; architect/security named confirmation pending | architect + security + product | this document | 2026-11-12 |
| 16 | Stage 2A scope | **full, committed by product decision 2026-11-12** — `W1a+W1b+W2c1a` + `W2a2+W2b2+W2c2`; `W2c1b` — Stage 2B cleanup after `W7b2a2`; no retention review | architect + product owner | §0.6 | 2026-11-12 |
| 17 | FSCP cutover consumer/rollback | `W2c1a` — Stage 2A SoT + TS fallback; **production envelope write/legacy wipe only after `W2c2` keyring/meta MAC + `FscpEpochCheck`; before that — shadow/parity**; `W2c1b` — Stage 2B after `W7b2a2` (30-day canary + TS removal); flag mechanism + ≤5 min rollback; после первого production envelope write flag-rollback запрещён (re-unlock + key-backup restore); old TS tab forced reload/feature-disable; fixture `old-ts-tab+new-rust-tab` | FSCP owner + security owner | §8.2, §8.3 | 2026-11-12 |
| 18 | Media sign access + byte route | requester auth; foreign `media_id` → 403; internal/media-origin-only | media owner + security owner | `signed_urls.md` §4 | 2026-11-12 |
| 19 | Logout refresh revocation | refresh family revoke server-side; bridge token bound to session/epoch, revoked on logout; `bridge:lock`/`logout` ack + retry; lock on 401/renew failure | auth owner + security owner | §8.3 | 2026-11-12 |
| 20 | Legacy migration spec | exact mapping + fixtures; `fscp.profile`/`fscp.session`/`fscp.keyBackup`; W2c1a hard gate | FSCP owner + client lead | `documents/security/legacy_state_migration.md` | 2026-11-12 |
| 21 | Crate/feature budget | **accepted: 12 Flora.Client crates, 3 wasm profiles (`core`/`fscp`/`chat`), bridge/FFI ABI + entry contract; new crate/ABI only with consumer + retirement plan** | architect + Flora.Client owner | §8.1 | 2026-11-12 |
| 22 | OTA Mobile policy | bundled-only v1 | mobile lead | pre-execution §3 | |
| 23 | Migration manifest | import/discard per kind | FSCP owner | pre-execution §4 | |
| 24 | `tools/architecture.toml` | schema + owner + generator | architect | pre-execution §6 | |
| 25 | Execution plan | agent waves + review + verification budget | architect | pre-execution §1 | 2026-11-12 |
| 26 | Route list | Tier 1 = 9 screens + root; Stage 2A consumers `/feed` + `/login`; `/messages` Tier 2 committed: W2d domain-only, production W7b2a2; Tier 2 non-chat after G2 (outside W7c DoD); Gov W8; Tier 3 deferred. **Superseded 2026-12-12: §1.2 item 44 (Tier 2 — committed, ADR-29).** | web lead + product owner | `committed_routes.md` | 2026-11-12 |
| 27 | Execution capacity | AI-implemented; speed not priority; agent waves/review/verification/context budget fixed; verification not cut | architect | ADR-20 §1; transition W0a | 2026-11-12 |
| 28 | Chat wasm budget | `chat` ≤1.3 MB compressed / startup ≤300 ms target; **UI sub-budget ≤0.7 MB compressed inside 2.0 MB route group**; W0a spike must measure full `chat+UI` route group; fallback — lazy crypto worker/module, route-group split or ADR; no silent increase | Flora.Client owner + perf owner | `budgets.md` feasibility note | 2026-11-12 |
| 29 | Execution errata (B) | `W2c1` split: `W2c1a` Stage 2A; `W2c1b` Stage 2B after `W7b2a2`; `W7c` depends on `W2c1b`; estimates re-scope pending; no product scope change | architect + FSCP owner + product owner | this record; transition | 2026-11-12 |
| 30 | ADR-09/10/11/12/13/14/15 status | **ADR-10/11/14 accepted 2026-11-22 (content; named sign-off pending)**; ADR-10 — messaging/media/Lax, waiver for production chat not allowed; ADR-11/14 — G1/G2 quality gates; ADR-09/12/15 remain proposed target inputs. Dependent waves P4-4/P5-1 unblocked in content; named sign-off still gates P4 exit/production | architect + security owner | ADR README + status-matrix | 2026-11-22 (content) |

## 1.1. Rev 20.6 review closure gates (2026-11-12)

Дополнительные гейты независимого ревью. Product scope не меняется; W0b блокирован до их закрытия/waiver там, где указано.

| # | Item | Decision | Owner | Evidence | Date |
| --- | --- | --- | --- | --- | --- |
| 31 | ADR-10 / chat | **Hard gate:** ADR-10 accepted 2026-11-22 (content; named sign-off pending), не waive; до `W7b2a2`/`W7a3`; замена — только superseding ADR с эквивалентной изоляцией | security + web | ADR-10 + §0.7 | 2026-11-22 (content; sign-off pending) |
| 32 | ADR-04 / W6b | ADR-04 accepted/waived до `W6b`; ADR-03 — только Desktop | design + web | ADR-04 + `transition.md` §11 | pending |
| 33 | Baseline rows 1–29 | Web/Mobile baseline filled and signed (измерено или `N/A (new artifact)` по `baseline_capture.md` §1.8); Desktop rows 30–32 — не W0b blocker | perf/CI | `baseline_capture.md` | pending |
| 34 | Normative doc sign-off | `legacy_state_migration.md` (FSCP + client + security), `client_state_envelope.md` (item 20/23), `signed_urls.md` (media + security; ADR-10 accepted 2026-11-22 content) | FSCP + client + security + media | sign-off tables | ADR-10 content 2026-11-22; sign-offs pending |
| 35 | Native media sign | `flora-api` native public `POST /media/sign` (Bearer/rate-limit/access); media origin cookie-free; media-byte internal | media + security | `signed_urls.md` §4.1 | W0a target |
| 36 | Residual topology | После `W7c` Rust shell — единственная browser auth edge; Next.js — upstream renderer за shell; Tier 2 non-chat/Tier 3 вне 0-TS DoD; `W7b2a1` — Tier 1 only. **Superseded 2026-12-12: §1.2 item 45 (Tier 2 committed; W7b2a1 — Tier 1 + Tier 2).** | web + product | `committed_routes.md` | W0a target |
| 37 | StateKind registry | `tools/architecture.toml` `state_kinds` + CI uniqueness/owner | architect | item 24 extension | W0a target |
| 38 | `profile_id` / key meta | `profile_id` per origin; `ClientStateKeyMeta` MAC includes `account_id`/`profile_id` | client + security | `client_state_envelope.md` §3/§4 | W0a target |
| 39 | Next.js transitional security | Owner web + security; critical/high CVE patch SLA fixed in W0a; Next.js supported until `W7c`; decommission gate | web + security | `next_architecture.md` §9.2; W7c | pending |

## 1.2. 2026-12-12 end-state errata (append-only)

Items 26/36 остаются историческим baseline 2026-11-12 и не переписываются; действующие значения — строки ниже.

| # | Item | Decision | Owner | Evidence | Date |
| --- | --- | --- | --- | --- | --- |
| 44 | Route list end-state (errata к item 26) | Tier 2 non-chat — committed, входит в `W7b2a1`/`W7c` 0-TS DoD; `apps/web/app` — 22 page-файла, Gov — 10; Tier 3 — вне DoD; `committed_routes.md` обновлён | web lead + product owner | [`ADR-29`](../adr/adr_29_client_end_state.md); `implementation_plan.md` §18 | 2026-12-12 |
| 45 | Residual topology (errata к item 36) | После `W7c` Next.js остаётся только для Tier 3; `W7b2a1` — Tier 1 + Tier 2 non-chat; no residual для инвентаря | web + product | [`ADR-29`](../adr/adr_29_client_end_state.md); `committed_routes.md` | 2026-12-12 |
| 46 | Client trellis + visual parity | Размещение web/Gov/mobile — fine-клетки, nudge — только ledger; visual parity и data-plane parity — гейты cutover | design + web + mobile | [`ADR-28`](../adr/adr_28_client_trellis.md), [`visual_parity.md`](visual_parity.md) | 2026-12-12 |

## 2. W0b entry checklist

**Граница:** чек-лист смешивает entry criteria и первые W0b-коммиты. Decision/baseline/signature-пункты закрывает W0a (P0); scaffold-пункты (`artifacts/contracts`, `apps/_shared`, `architecture.toml`, CI scopes, validator) — первые коммиты W0b (P1). Разграничение — [`implementation_plan.md`](implementation_plan.md) §3–§4.

- [ ] Все W0a items closed или waived с owner/date; **ADR-10/11/14 accepted 2026-11-22 (content; named sign-off pending); ADR-09/12/13/15 acceptance/waiver recorded (item 30)**; **items 31–39 гейтят зависимые волны: ADR-10 accepted before chat; ADR-04 accepted before W6b; native media/residual/state-kind/profile/Next.js SLA — before their waves.**
- [ ] Stage 2A full + W2d/chat committed записаны; **W2d — domain-only, production chat W7b2a2**; W9e removal — committed route list (Tier 1 + Tier 2 + chat), residual отсутствует.
- [ ] FSCP cutover consumer/rollback decision signed; legacy migration spec + fixtures (`fscp.profile`/`fscp.session`/`fscp.keyBackup`).
- [ ] Media signing per media-owning module + requester access + media-byte route internal; logout refresh revocation.
- [ ] Crate/feature budget accepted; OTA/migration manifest/architecture.toml/execution plan closed.
- [x] ADR-16 rev 20 + errata accepted; ADR-20 accepted.
- [x] Web Tier 1 — recorded; signature waived 2026-11-26 (§1.2); Gov Tier 1 — recorded; signature waived 2026-11-26.
- [ ] `artifacts/contracts` scaffold создан; `artifacts/contracts/{shell,bff,bridge}` SoT paths зафиксированы.
- [ ] `apps/_shared` split выполнен (web/desktop).
- [ ] `tools/architecture.toml` schema + owner генератора.
- [ ] Budget baseline отчёт приложен; absolute-гейты зафиксированы. **Open: item 11; W0b blocked until measured or `N/A (new artifact)` per `baseline_capture.md` §1.8; rows 1–29 (web/Mobile) — W0b gate, Desktop 30–32 — не блокер.**
- [ ] Feature-matrix CI + auth adversarial suite scope записаны; Next.js transitional security owner/SLA recorded (item 39).
- [ ] `pwsh ./tools/validate_architecture_rust.ps1` — passed.
- [x] W0a record: product owner signed 2026-11-12.
- [ ] Architect/security named confirmation pending (W0b blocked until signed); **legacy/client-state/signed-urls sign-off — item 34**.

## 3. Residuals (не блокируют W0b, но имеют owner/date)

| Residual | Owner | Review |
| --- | --- | --- |
| `UpstreamContext` public-key distribution | security owner | W7a |
| Canary thresholds | FSCP owner + security owner | W2c1a |
| Web Tier 1 architect/security sign-off (product owner approved 2026-11-12) | web lead + security owner | W0a item 4 |
| Tauri 2 -> custom host fallback decision (если spike не проходит secure origin/IPC/native modules) | mobile lead | W0a item 7 |

## 4. Signatures

| Role | Name | Date | Signature |
| --- | --- | --- | --- |
| Architect | named confirmation pending | | W0b blocked until named sign-off |
| Security owner | named confirmation pending | | W0b blocked until named sign-off |
| Product owner | user (chat directive) | 2026-11-12 | approved |

## 5. Normative doc sign-off (rev 20.6)

| Документ | Owner | Требуется до | Статус |
| --- | --- | --- | --- |
| `legacy_state_migration.md` | FSCP owner + Flora.Client lead + security owner | W2c1a | unsigned |
| `client_state_envelope.md` | architect + security owner | W0b / W2c2 | target-normative; item 20/23 pending |
| `signed_urls.md` | media owner + security owner | W7a3 | ADR-10 accepted 2026-11-22 (content); named sign-off waived by user decision 2026-11-22 (signatures not required) |
| `budgets.md` / `baseline_capture.md` | perf/CI + architect + security | W0b | baseline pending |

## 6. Rev 21.3 errata (2026-11-15)

Append-only: items 16/17/29 не переписаны — ниже меняется только их формулировка `W2c1b`.

| Item | Rev 21.3 wording | Норма |
| --- | --- | --- |
| 16 / 17 / 29 | `W2c1b` — aggregate label. `W2c1b-security` — non-chat TS removal after fallback window, **not gated on `W7b2a2`**; `W2c1b-chat` — 30-day canary + chat TS removal, after `W7b2a2`. `products/fscp/ts` removal belongs to `W2c1b-security`. | `W7c ← W2c1b-security`; `W7c ← W2c1b-chat ← W7b2a2 ← ADR-10`; no permanent dual-stack; flag-rollback rule (item 17) unchanged. |

Product scope, Stage 1/2A/2B/W9 DoD, security-модель и гейты не меняются. Источник — [`next_architecture.md`](../../next_architecture.md) §0.9; статусы — [`status_matrix.md`](status_matrix.md).

## 7. Choices 2026-11-15 (rev 21.3 choices closure)

Записи закрывают открытые альтернативы W0a; формулировки items 1–39 и 16/17/29 не переписываются. Product scope и волны не меняются.

| # | Item | Decision | Owner | Evidence | Date |
| --- | --- | --- | --- | --- | --- |
| 40 | Native token binding | **DPoP (RFC 9449), ES256.** Per-device non-exportable key в OS secure store; proof (`htm`/`htu`/`iat`/`jti`/`ath`) на каждом native public запросе; `cnf.jkt` + refresh family binding; plain Bearer rejected; replay cache per `jkt` (sticky, no Redis on hot path); app attestation — optional issuance-time check; Desktop — DPoP only | security owner + Mobile lead | [`token_lifecycle.md`](../security/token_lifecycle.md) §3/§4; W9c1 gate | 2026-11-15 |
| 41 | Shell → `flora-api` service identity | **Short-lived service JWT** (EdDSA, KMS-backed `kid` ring): `aud=flora-api-internal`, TTL ≤5 min, refresh at 50%, overlap ≥ TTL + 60 s; revocation — `kid` retirement; non-shell probe 403/404; network allow-list — second layer; mTLS — escalation при service mesh/SPIFFE | architect + security owner | [`next_architecture.md`](../../next_architecture.md) §9.2; `transition.md` W7a1 | 2026-11-15 |
| 42 | i18n SoT/codegen | **ICU MessageFormat 1 subset** in `i18n/<locale>/*.json`; codegen Rust (`flora-ui`) + Android `strings.xml`/`plurals` + iOS `Localizable.strings`/`.stringsdict`; `select` — generated per-case keys; числа/даты/валюты — platform formatters; fallback `ru → en`; `i18n-parity` (en/ru/ar, plural categories, RTL, long strings) | web + mobile + design | [`pre_execution_decisions.md`](pre_execution_decisions.md) §11.3; W6b/W9a/M1 | 2026-11-15 |
| 43 | ADR-23 / framework contingency | **[`ADR-23`](../adr/adr_23_framework_contingency.md) — `accepted` 2026-11-15** (errata to ADR-22): Leptos primary; Dioxus — contingency, activation only by recorded ADR-20 §10 framework-spike decision; no superseding ADR; one substrate in production | architect + Web owner | ADR-23 status; W0a/framework spike | 2026-11-15 |

Audit trail: product-owner decision 2026-11-15; architect/security named confirmation остаётся pending в §4 и не подменяется этой записью.

## 8. Rev 21.3 errata — item 14 (2026-11-16)

Append-only: item 14 не переписывается; фиксируется только граница scaffold (P0-D7, `implementation_plan.md` §3.1).

| Item | Rev 21.3 wording | Норма |
| --- | --- | --- |
| 14 | `apps/_shared` — logical split web-only: `apps/_shared/server` (канон, без `/web/`) + `apps/_shared/ui`; `apps/_shared/web` и `apps/_shared/desktop` не создаются (Desktop — reserved); `libs/flora_tokens` — единственный token-крейт (P4-1a), без `apps/_shared/tokens`. | [`pre_execution_decisions.md`](pre_execution_decisions.md) §7; [`implementation_plan.md`](implementation_plan.md) §4 P1-9; [`w0b_scaffold_plan.md`](w0b_scaffold_plan.md) §2 |

Item 29 split (`W2c1b-security`/`W2c1b-chat`, `W7c` зависит от обеих фаз) уже зафиксирован в §6; здесь не дублируется.

## 9. Choices 2026-11-22 (content; named sign-off pending)

Записи фиксируют решения D1–D10 из сессии P4-3 live; продукты/волны не переписываются. Нормативные детали — в указанных документах; имена и даты подписей остаются за владельцами.

| # | Item | Decision | Owner | Evidence | Date |
| --- | --- | --- | --- | --- | --- |
| 44 | ADR-10/11/14 | **accepted 2026-11-22 (content)**; ADR-10 — web isolation без waiver для production chat; ADR-11 — pilot-then-commit, G1/G2 quality gates; ADR-14 — single DOM substrate | architect + security + web | [`ADR-10`](../adr/adr_10_web_isolation.md), [`ADR-11`](../adr/adr_11_stage2_pilot.md), [`ADR-14`](../adr/adr_14_web_single_substrate.md) | 2026-11-22 (content) |
| 45 | P0-D10 form trust | **mitigate:** shell-owned `FormSchema`, hidden token/CSRF, field allowlist; compromised upstream → `403`; accept residual не выбран | security + web | [`web_upstream_trust.md`](../security/web_upstream_trust.md) §7; `no_js_form` tests | 2026-11-22 (content) |
| 46 | P0-D11 after-window | **`403` (`Forbidden`)** после окна идемпотентности; `409` — только in-flight; страницы с токеном — `no-store` + `Vary: Cookie`. **Implementation (agent, 2026-11-22):** `DEFAULT_AFTER_WINDOW_POLICY = Forbidden`; `Conflict` — только явный `with_after_window_policy`; тесты `after_window_default_is_forbidden`, `default_gate_forbids_after_the_idempotency_window`. Residual: live form-route wiring. | security + web | [`web_upstream_trust.md`](../security/web_upstream_trust.md) §7 | 2026-11-22 (content) |
| 47 | Anonymous no-JS rate-limit | per-IP + per-route fixed window в `ReplayStore` (fail closed) + honeypot/min-fill-time; стартовое предложение — 10/min и 100/day на IP+route; лимиты — операционные. **Implementation (agent, 2026-11-22):** `form_rate_limit::FormRateLimiter` + `ReplayStore::increment_with_ttl` (`rate:`), `FORM_HONEYPOT_FIELD`, `verify_submission_timing`; тесты `minute_limit_rejects_the_eleventh_attempt`, `day_limit_rejects_the_101st_attempt`, `store_failure_is_unavailable_and_never_allow`, `honeypot_and_min_fill_time_reject_bots`. Residual: live form-route wiring, observability. | security + web | [`web_upstream_trust.md`](../security/web_upstream_trust.md) §7 | 2026-11-22 (content) |
| 48 | Media-id / kind resolution | owner prefix `cnt_`/`msg_`; kind резолвится внутри media-owning module по его таблицам; registry/новый формат id не вводятся; unknown/ambiguous/foreign → 404/403 | content + messaging + web | [`signed_urls.md`](../media/signed_urls.md) §1 | 2026-11-22 (content) |
| 49 | Media-origin topology | один `media.flora-s.net`; cookie-free; combined public ring через `GET /internal/media/keys` (loopback/mTLS); bytes — internal `flora-api` route v1; CORP `cross-origin`, CORS allowlist shell origins | web + infrastructure | [`signed_urls.md`](../media/signed_urls.md) §1.1 | 2026-11-22 (content) |
| 50 | P5-0 G1 dev-velocity | `time-to-change` = flag-on − first commit; median+p95; ≤ 2× React baseline (spike), W7c ≤ baseline × 1.10 | perf/CI + architect | [`budgets.md`](../perf/budgets.md) G1 row; [`baseline_protocol.md`](../perf/baseline_protocol.md) §5 | 2026-11-22 (content) |
| 51 | P5-0 G2 product-value + cache/navigation | task success ≥ 90% (n≥8, 3 journeys), 0 critical errors; error-free session ≥ 99%; snapshot default authenticated, свежесть 30 s, mutation invalidation; warm back-nav ≤ 200 ms p75; no second cache | product owner + perf/CI | [`budgets.md`](../perf/budgets.md) G2 rows | 2026-11-22 (content) |
| 52 | P5-1 route set | `/feed`, `/profile/[username]`, `/rules` — 3 read-only routes без wasm; `/login` не входит | web lead + architect | [`committed_routes.md`](committed_routes.md) §P5-1 | 2026-11-22 (content) |
| 53 | Data-plane service identity (P4-1b/P6-1) | `aud=shell-upstream`, `iss=nextjs:<app>`, EdDSA, ring shell, TTL — тот же кап, что service JWT; loopback/mTLS; cookies/`Origin`/path вне scope отклоняются; `aud=flora-api-internal` не переиспользуется | security + web | [`web_upstream_trust.md`](../security/web_upstream_trust.md) §8 | 2026-11-22 (content; implementation — P4-1b/P6-1) |
| 54 | Redis HA / KMS target | managed Redis 7 HA, TLS/auth, `noeviction`; KMS-backed Ed25519, active/retiring `kid`, private key не покидает KMS; infra + security | infrastructure + security | [`shell_degradation.md`](../security/shell_degradation.md) §4 | 2026-11-22 (content; provisioning pending) |

Named sign-off, exact limits/spend and provisioning dates for rows 44–54 are still `<fill>`; content acceptance does not replace them.

## 10. Closure errata — 2026-11-26 (human gates)

Append-only: формулировки items 1–39 не переписываются. Signature-компонент human-гейтов снят
решением пользователя 2026-11-22 («signatures not required»); записи ниже фиксируют закрытие/
waiver, а не проведённые ревью. Реестр решений — [`human_gates_closure.md`](human_gates_closure.md).

| Item | Closure | Basis | Date |
| --- | --- | --- | --- |
| 4 | Web Tier 1 named sign-off — closed (waiver-based); item 4 закрыт | P6-1 agent closure 2026-11-23 (все Tier 1 non-chat routes, per-route evidence); signatures not required 2026-11-22 | 2026-11-26 |
| 15 | W0a record: architect/security named confirmation — signature-компонент waived; content не меняется | user decision 2026-11-22 | 2026-11-26 |
| 30 | ADR-10/11/14 named sign-off — waived; content accepted 2026-11-22 | user decision 2026-11-22 | 2026-11-26 |
| 31 | ADR-10 hard gate — остаётся content-gate; waiver подписи не ослабляет изоляцию | ADR-10 accepted content 2026-11-22 | 2026-11-26 |
| 34 | `legacy_state_migration.md`/`client_state_envelope.md`/`signed_urls.md` named sign-off — signature-компонент waived (signed_urls уже 2026-11-22) | user decision 2026-11-22 | 2026-11-26 |
| 35–39 | Ratify items + SLA content — content stands; named confirmation waived | user decision 2026-11-22 | 2026-11-26 |
| P0-D10/D11 | Named sign-off waived; content 2026-11-22 (`mitigate`; `403` after window) stands | user decision 2026-11-22; `no_js_form`/`form_token` tests | 2026-11-26 |
| Security sign-off P3/P4/P6 | Signature waived; evidence dossiers stand; формальный review — re-entry до production cut/W7c | user decisions 2026-11-21/2026-11-22 | 2026-11-26 |

Не закрыто этой записью: G2, P0-D13, P0-E3, ADR-04, P3-G/P0-B6, provisioning (messaging/media/
Redis/KMS), data-loss acceptance, residual-topology acceptance — см. реестр §3–§4.

## 11. Implementation-first directive — 2026-11-26

Append-only: items 1–39 не переписываются. Директива пользователя: строим всю архитектуру и
приложения сейчас; календарных рамок нет; production release выполняет product owner после
неформальных тестов; правки плана в части способа реализации разрешены; новых архитектурных
решений не вводится. Production-only гейты становятся release-чеклистом оператора, не блокерами.

| Item | Record | Basis / evidence | Date |
| --- | --- | --- | --- |
| P0-D13 | Календарное окно TS-fallback и forced date не устанавливаются (waived-date). Fallback закрывается стартом `W2c1b-security` (P6-3a); production release — оператор | user directive 2026-11-26; links P3-G/P6-3a | 2026-11-26 |
| P0-E3 | Spike-note closed (waiver-based): Leptos/один substrate подтверждён ADR-23 + evidence P4-1b/P5-3/P6-1; native Compose/SwiftUI + FFI spike — device lab P7-3; CSS/TT proof — P5-2/P5-4 | user directive 2026-11-26 | 2026-11-26 |
| ADR-04 | `accepted` (content): `design/*.json` — единственный design-SoT; tokens/grid parity зелёные; W6b исполнен в P4-1a/P4-1b | user directive 2026-11-26 | 2026-11-26 |
| P5-4 (G2) | G2 closed (waiver-based): technical evidence стоит; product-value study — post-release активность оператора; cache/navigation/IME — W7c; production release — оператор | user directive 2026-11-26; P5-4 pre-flight 2026-11-22 | 2026-11-26 |
| P6-3b wipe | Sealed-vault wipe data-loss pre-accepted для состояния, покрытого key-backup restore; непокрытое состояние — residual-запись до wipe | user directive 2026-11-26 | 2026-11-26 |
| P6-5 residual topology | Текущий residual list принят на closure без открытых P1/P2; production release — оператор | user directive 2026-11-26 | 2026-11-26 |
| P3-G / P0-B6 / provisioning / canaries / W7c | Release-чеклист оператора (production import, RPO/drill, messaging/media origin, Redis HA, KMS, 30-day canary, W7c-измерения); не блокируют реализацию | user directive 2026-11-26 | 2026-11-26 |
| End-state scope | Tier 2 non-chat (инвентарь `apps/web/app`, 22 page-файла) и Mobile auxiliary (47 файлов) входят в DoD; visual parity с TS-версией — обязательный гейт | user directive 2026-12-12 | 2026-12-12 |

Следствие: P6-2/P6-3a/P6-3b/P6-5/P6-6 code slices идут без ожидания production-гейтов;
production cutover не объявляется агентом. Реестр — [`human_gates_closure.md`](human_gates_closure.md).
