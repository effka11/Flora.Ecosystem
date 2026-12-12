# Pre-execution decisions — W0a

**Статус:** `proposed` W0a. **Нормативная база:** [`ADR-20`](../adr/adr_20_pre_execution_closure.md). **Реализация:** ИИ-агенты; **скорость не приоритет**; оценки — единицы сложности и проверки, не календарные обещания. Главный дефицит — независимое ревью, интеграция и верификация, а не написание кода. **Rev 21 (2026-11-14):** Mobile UI substrate — native Kotlin/Compose + Swift/SwiftUI + Rust core ([`ADR-22`](../adr/adr_22_platform_ui_substrates.md)); ADR-19 superseded; Tauri/WebView Mobile items в этом файле — исторические, действие прекращено. Web — Leptos; Desktop — reserved.

Этот файл фиксирует 8 решений W0a, их обоснование, условия пересмотра и порядок. Он не заменяет ADR-20: ADR задаёт гейты, этот файл — выбранные ветки. **Скорость не приоритет** означает: fuzzing/differential/SR/IME/security review не сокращаются ради даты; verification budget фиксируется до старта волны.

## 1. Route list и execution capacity

**Решение:** committed Stage 2B ограничивается **Tier 1** — 9 экранов Web + root redirect; Tier 2 — после G2 по одной route group; Tier 3 — deferred. **2026-12-12 errata:** Tier 2 non-chat — committed ([`ADR-29`](../adr/adr_29_client_end_state.md)); см. ниже. **Web Tier 1 подписывается в W0a; Gov Tier 1 — W8 start gate, не W0a.** Список и правила — [`committed_routes.md`](committed_routes.md).

**2026-12-12 (user decision, errata):** end-state расширяет scope до Tier 2 non-chat (11 экранов; полный инвентарь `apps/web/app` — 22 page-файла, Tier 1 + Tier 2 + chat) и Mobile auxiliary (12 файлов; всего 47); `W7b2a1` — Tier 1 + Tier 2; Tier 3 остаётся вне DoD; visual parity с TS-версией — обязательный гейт. Запись — [`implementation_plan.md`](implementation_plan.md) §18.

**Execution capacity:** W0a фиксирует **agent waves**, владельца review, verification budget и context budget на волну; human review — обязательный ресурс. Один агент без независимого ревью не допускается для crypto/security-путей.

**Почему:** при ИИ-реализации узкое место — не набор кода, а проверка. Каждый лишний маршрут добавляет a11y/IME/SEO-матрицу, contract surface, regression surface и ревью. Tier 1 покрывает все швы Stage 2B (SSR, hydration, формы, динамический маршрут, список, SSE, no-JS), не втягивая chat/messaging origin, Gov public-sector и music/media.

**Пересмотр (обновлён 2026-12-12):** Tier 2 non-chat — committed решением пользователя ([`ADR-29`](../adr/adr_29_client_end_state.md)), входит в `W7b2a1`/`W7c`; отдельный route-group ADR не требуется; Tier 3 — deferred; chat — committed W2d, production UI — W7b2a2; Gov — после G2 + W8.

## 2. Framework: Leptos product preference, Dioxus only after hard fail + explicit decision

**Решение:** 2-недельный scope-boxed spike на Leptos с одним vertical slice; Dioxus — только после hard fail Leptos и **явного решения пользователя**; если hard fail оба — пересмотр продуктового требования отдельным ADR, а не третий framework.

**Hard gates spike:**
1. axe: 0 critical/serious; keyboard-only; screen-reader smoke.
2. Формы: validation/errors/autofill без ручных костылей.
3. Router: nested routes, back/forward, focus announcer.
4. i18n: pluralization + RTL.
5. CSP: `style-src` nonce/hash без `unsafe-inline`.
6. Hydration: mismatch воспроизводим и исправим.
7. Perf: wasm size/startup в бюджете +20%, не хуже.
8. Dev velocity: time-to-change репрезентативного экрана ≤ 2× React-базиса.
9. CSP dynamic: `style-src-attr 'none'` на dynamic list/drag/animation; `setAttribute('style')` запрещён; dynamic values — classes + `flora-ui::style_props` (`style.setProperty('--flora-*', …)` only; no direct `style.*` assignment).
10. Trusted Types: `require-trusted-types-for 'script'` на hydration/user content; raw `innerHTML` sink без policy — fail.

**Почему Leptos first:** fine-grained reactivity, SSR/hydration через `leptos_axum`, меньший wasm, хорошая сочетаемость с Rust-shell. Dioxus ближе к React-модели и может быть проще для форм, но его SSR/hydration и web-экосистема требуют доказательства. Spike проверяет стоимость доведения до гейта, а не наличие функции.

**Пересмотр:** при hard fail Leptos по 2+ пунктам — Dioxus только с явным решением пользователя; при hard fail обоих — product ADR. «2 недели» — scope-box против бесконечного spike, не обещание скорости.

## 3. OTA Mobile: bundled-only v1

**Решение:** UI wasm и native core поставляются одним app release. **Никакого OTA исполняемого wasm в v1.** Server-driven остаются конфиг, фича-флаги и контент. `bridge_abi_version`/`ui_build_id` сохраняются для dev/internal builds, обнаружения повреждённой пары и телеметрии.

**Почему:** store policy на динамическую загрузку wasm — зона юридического риска; OTA создаёт матрицу `ui_build_id` × `bridge_abi_version` × native core; безопасность требует signed bundle, manifest, rollback и anti-rollback; bundled UI предсказуем для offline/старта.

**Пересмотр:** перед W9e, если store policy даст явное разрешение и появится signed rollback + ABI-матрица; тогда — отдельный ADR, не расширение текущего bridge.

## 4. State migration: import critical, discard cache

**Решение:** миграция выполняется в **W2c1a**, пока TS ещё читает legacy state; `W2c1a` включает минимальный `StateStore`, `W2c2` — hardening/keyring/rotation. **Импорт фиксирован в `W2c1a` (Stage 2A); `W2c1b-security` (non-chat; not gated on `W7b2a2`) / `W2c1b-chat` (после `W7b2a2`) — удаление TS, не окно импорта.** Если flag-rollback после импорта признан небезопасным, rollback — re-unlock + key-backup restore. Стратегия по `kind`:

| `kind` | Стратегия | Почему |
| --- | --- | --- |
| `fscp.profile` | **import** | Device identity private keys; без него device не восстановит FSCP |
| `fscp.session` | **import** | Ratchet/session нельзя терять; иначе re-pairing и потеря истории |
| `fscp.keyBackup` | **import** | Путь восстановления; без него re-unlock может не помочь |
| `chat.cache` | **discard/rebuild** | Кэш, не источник истины; миграция добавляет риск |
| `session.meta` | **discard/re-auth** | Восстанавливается из cookie/session |
| W2d kinds | **import/rebuild** | W2d committed; W2d — domain-only; production chat surface — W7b2a2 |

Legacy state остаётся read-only до конца canary; после canary — удаление. Нечитаемый/битый `kind` — **fail closed**: re-unlock + key-backup restore, явное сообщение, security event; silent reset запрещён.

Canary: 1% → 10% → 50% → 100%; метрики — decrypt failures, unlock failures, key-backup restore failures, доступ к истории. Тесты: two tabs, crash mid-migration, unknown newer version, cross-account/profile swap, multi-device (A мигрировал, B ещё TS).

**Почему:** импорт критичного состояния сохраняет доверие и историю; кэш и session metadata не стоят риска миграции. W2c1a — единственное окно, когда TS ещё умеет читать legacy.

**Пересмотр:** если импорт `fscp.session` невозможен для части устройств — заранее объявить re-unlock + key backup как обязательный UX, а не обнаружить на canary.

## 5. Media signing keys: Ed25519 + `kid` ring

**Решение:** media-owning module per media domain — `flora-content` для general media, `flora-messaging` для chat attachments; каждый владеет своим signing key/KMS/`kid` ring и проверкой requester→media_id; shared `media-signing-contracts` DTO; no cross-module signing delegation. Media origin держит combined public key ring и выбирает ключ по `kid`. TTL: 5 мин private, до 1 ч public. Overlap: ≥ max URL TTL + browser cache + 60 s skew; для `scope=public` — дополнительно CDN cache; private URL не кэшируется shared CDN. Ротация 30–90 дней; emergency revoke — удаление `kid`, все outstanding URL падают, security event. Rate-limit выдачи; redaction логов; `Referrer-Policy`; без полного URL в аналитике.

**Почему Ed25519:** media origin получает только public keys; приватный ключ остаётся в KMS media-owning module; ротация и least privilege чище HMAC. Если media origin не умеет Ed25519 — HMAC key ring с согласованной ротацией.

**Пересмотр:** привязка к получателю — только shell-прокси/fetch+`Authorization`, не расширение bearer-URL; one-time nonce для чувствительных медиа — отдельным ADR.

**Kind resolution (2026-11-22, content):** owner-префикс `cnt_`/`msg_` выбирает модуль; kind резолвится внутри media-owning module по его таблицам (content — post image/video/poster/avatar; messaging — image/voice/video); registry и новый формат id не вводятся; unknown/ambiguous → 404/403. Media-origin topology — [`signed_urls.md`](../media/signed_urls.md) §1.1.

## 6. Generated tables: `tools/architecture.toml` — SoT

**Решение:** `tools/architecture.toml` — единственный источник графа продуктов/крейтов, owners, allowed edges, ABI, conformance, platform, status. Генератор выдаёт §10.1 `next_architecture.md`, `status_matrix.md`, edge list для mermaid. `validate_architecture_rust.ps1` читает тот же TOML; CI job `architecture-docs` падает на diff. В Markdown — маркеры `<!-- BEGIN GENERATED:... -->`.

**Почему:** документ уже дрейфовал после 20 ревизий; ручная синхронизация §10.1/status/mermaid — проигрышная игра. Генератор — 3–5 дней работы, экономит ревью на каждой волне.

**Пересмотр:** если генератор выходит за неделю — начать только с §10.1/status, mermaid оставить hand-written + edge-check.

## 7. `apps/_shared` split: web/desktop до новых крейтов

**Решение:** физический split в W0b, до создания новых крейтов:

```
apps/_shared/
  server/          # axum shell, schema
  ui/              # flora-ui (DOM/browser)
  tokens/
  desktop/         # future desktop-only (не создаётся)
    ui-driver/
    fgce-adapter/
    text-adapter/
    canvas-ui/
```

Имена крейтов не меняются (`flora-ui`, `ui-driver`, …), только пути. `flora-ui` остаётся в `apps`, потому что он DOM/browser-specific и зависит от web-sys; `libs` — host-neutral. Канонический путь shell — `apps/_shared/server` (без `web/`); `apps/_shared/desktop/*` — future Desktop, не создаётся.

Один механический коммит: `git mv`, workspace members, globs валидатора, ссылки в docs, `cargo metadata` + validator + link-check. Не смешивать с содержательными правками.

**Почему:** новые крейты и артефакты умножат path churn; split дешевле сделать сейчас, чем после W0b.

**Пересмотр:** если path churn блокирует W0b — логическая группировка в docs сейчас, физическая — после первых крейтов.

## 8. Acceptance ADR-20: один ADR, условия, без ожидания spike

**Решение:** ADR-20 принят 2026-11-12 одним ADR; framework spike остаётся gate, не условием принятия. ADR-20 определяет гейты, а не исходы.

**Условия принятия (приложить к W0a):**
1. Tier 1/2/3 + execution plan (agent waves/review/verification) — [`committed_routes.md`](committed_routes.md).
2. Framework spike report — scope-box + hard gates §2.
3. Migration manifest — таблица `kind`/strategy/owner/test/rollback §4.
4. Media key rotation spec — owner/date §5; **owner — media-owning module per media domain (`flora-content` general, `flora-messaging` chat); shared `media-signing-contracts`**.
5. OTA policy — bundled-only v1 §3.
6. `tools/architecture.toml` schema + owner генератора §6.
7. `apps/_shared` split — первый коммит W0b §7.
8. **Budget baseline capture** — [`baseline_capture.md`](../perf/baseline_capture.md) по профилям [`budgets.md`](../perf/budgets.md): baseline, absolute, owner, date, report hash; пустая строка блокирует item 11; без отчёта числа остаются `baseline × 1.10`, а не гейтом (INV-10).
9. **gRPC/protos decision** (архив или контракты выноса) и **план sunset dual-run Next.js ↔ Rust shell** — без записи Stage 2B стартовать нельзя.
10. **Feature-matrix CI + auth adversarial suite scope** (§8.3, `transition.md` W0a DoD): где живут, какой job, какой gate.
11. **W0a record** — `documents/plan/w0a_decision_record.md`: item, decision, owner, evidence, date, signer (architect + security owner + product owner); **product owner signed 2026-11-12; architect/security named confirmation pending**; Web Tier 1 approved by product owner 2026-11-12 (architect/security named sign-off pending); Gov Tier 1 — W8 start gate; product decisions 2026-11-12 recorded; **W0b entry checklist:** все W0a items closed/waived with owner/date; ADR-16 rev 20 + errata accepted; `artifacts/contracts` scaffold; `apps/_shared` split; validator green; **baseline item 11 open until measured**.

**Rev 21.2 additions к W0a:** ADR-10 — accepted 2026-11-22 (content; до W7b2a2/W7a3); ADR-04 — proposed до W6b/W9a tokens; canonical specs (`web-upstream-trust`, `origin-bridge`, `csp`, `ffi-abi`, `token-lifecycle`) входят в record; token lifecycle (web token-free); Next.js upstream read-only + form-scoped CSRF; FFI critical/droppable + snapshot/resync; backup cadence/RPO + stale/offline restore drill; `media-signing-contracts` в W2a1s; Web/Gov CI jobs; link-check/doc-lint; FGCE/`products/frc/ts`/`apps/_shared/server` path reconciliation.

**Post-review additions (2026-11-12):**
12. **Chat origin** — W2d/chat committed; Web `/messages` на messaging origin (Leptos UI); Mobile chat — native Kotlin/Swift UI + Rust core (W9c2); W9e all routes; `products/fscp/ts` removed at `W2c1b-security` (non-chat; not gated on `W7b2a2`); isolation mandatory, waiver not allowed.
13. **FSCP cutover consumer/rollback** — W2d committed; flag mechanism (signed release vs signed remote config) + ≤5 min rollback test; legacy import after first envelope write forbids flag-rollback.
14. **Media sign access** — per media-owning module; requester identity; owning module checks requester→media_id; media-byte route internal/media-origin-only; foreign `media_id` → 403.
15. **Logout refresh revocation** — refresh token family revoke server-side; stolen refresh after logout → 401.
16. **Legacy migration spec** — `documents/security/legacy_state_migration.md`: `fscp.profile`/`fscp.session`/`fscp.keyBackup` exact mapping/fixtures, idempotency, rollback; W2c1a DoD.
17. **Crate/feature/ABI budget** — W0a accepts `Flora.Client` crate/feature/ABI count; no crate without independent consumer/release cycle.

## 9. Server prerequisites (W2a1s)

**Решение:** Social-owned работа выносится в `W2a1s` до клиентских волн: (1) HTTP DTO из `flora_auth/src/http/mod.rs` → `flora-auth-contracts`; (2) `FscpEpochCheck` DTO → `flora-messaging-contracts`; `fscp-core` validates primitives (`last_epoch`/`last_sequence`), `flora-messaging` maps DTO → primitives; (3) epoch store → `flora-messaging`; (4) internal route → `flora-api`; (5) schema export → `artifacts/contracts` + generated copy → `flora-client-api-contracts`. Owners: `flora-auth` + `flora-messaging`. DoD: contracts → module implementation → wiring → tests; gates `cargo test -p flora-auth -p flora-messaging -p flora-api`, `contract-schema`. Клиентские волны W2a1/W2c2 только потребляют generated contracts; Social internals через boundary не проходят.

ADR-20 accepted 2026-11-12; W0b не стартует, пока W0a entry checklist не закрыт (baseline item 11 остаётся открытым до измерений); escape hatch — route-list cut, не формальное acceptance. Non-gating TODO допускается с owner/date и записью, что W0b от него не зависит.

## Порядок

```mermaid
flowchart LR
    A["1. Route list + execution plan"] --> B["8. Accept ADR-20"]
    B --> C["7. apps/_shared split"]
    C --> D["2. Framework spike"]
    B --> E["4. Migration manifest"]
    B --> F["5. Media key spec"]
    D --> G["W0b: crates + generator"]
    E --> G
    F --> G
    B --> H["3. OTA: bundled-only v1"]
    H --> I["W9a: handshake + policy"]
    G --> J["Stage 1 / 2A"]
```

**Почему такой порядок:** 1 → 8 фиксируют объём и правила; 7 убирает path churn до новых крейтов; 2 даёт главный ответ по UI; 4/5 — параллельные spec-задачи Stage 2A/2B; 3 решается сейчас, чтобы не тащить OTA в W9a; 6 — первый инженерный шаг W0b.

## 10. Review closure gate inputs (rev 20.1 + 2026-11-12)

Эти пункты — входы W0a, а не «разберёмся в волне». Они закрывают швы независимого ревью и не меняют product scope.

| Пункт | Решение | Гейт |
| --- | --- | --- |
| End-state | W7c удаляет Next.js для полного committed route list, включая `/messages`; Gov — отдельное committed W8; `products/fscp/ts` — `W2c1b-security`; `@flora/client-core`/`packages/flora_design` — W9e; residual отсутствует | W7c/W8/W9e/`W2c1b-security` |
| Auth edge | Rust shell front-door с W7a; Next.js upstream с `UpstreamContext`/`/_internal/upstream/*`; no cookies/CSP/CSRF | W7a |
| DEK keyring | DEK per `kind`; `ClientStateKeyMeta` per kind; `writes`/limit/state per kind; KEK shared | W0b/W2c2 |
| Entry contract | Production exports only `start`/`hydrate`/`on_sw_message`/`on_browser_event` + `entry_abi_version`; domain exports gated | W7b1 |
| Contract ownership | bff = behavior/policy; shell = wire + SSE envelope + `UpstreamContext`; one owner per field | W0b/W2b1 |
| No-JS auth | Proactive refresh before any request incl. POST; no replay after upstream 401; CSRF stable per session | W8 |
| CSP/TT | Spike gates `style-src-attr 'none'` + TT on dynamic UI | W0a/G1 |
| FCS split | W1a — historical FCS-1 parity; FCS-2 — отдельный `P-FCS2` (ADR-26); FCS-1 retired; ML-KEM/ML-DSA — FCS-2 core | P-FCS2 |
| UI wasm | Route-group cap 2.0 MB; UI sub-budget W0a; full-route-group spike W6b/W7b1 | W0a/G2 |
| Logout/restore/isolation | `bridge:lock/logout`; FSCP epoch check or re-unlock; `flora-api` separate endpoint mandatory | Stage 2A/2B |
| W2d closure | **Committed 2026-11-12:** W2d — domain-only; production chat surface + messaging origin — W7b2a2; Web `/messages` — Leptos UI W7b2a2; Mobile chat — native Kotlin/Swift UI + Rust core W9c2; no residual для committed route list | W0a/W7b2a2/`W2c1b-security`/`W2c1b-chat` |
| CSRF vs context | Stable `__Host-flora_csrf` отделён от 30-секундного `UpstreamContext`; anonymous Gov/public flow | W0a/W2b1 |
| Native edge | Ingress allow-list — shell only; native public DPoP-bound Bearer (ES256, per-device key) + rate-limit; plain Bearer rejected; app attestation — optional issuance-time check | W0a/W7a |
| Upstream keyring | KMS-backed key ring, `kid`, multi-instance, rotation/revoke | W0a/W7a |
| Profile MAC key | `ClientStateKeyMeta.mac_key_id`; KEK rotation re-MAC всех kind | W0a/W2c2 |
| FSCP epoch contract | server DTO `flora-messaging-contracts` (owner); generated copy `flora-client-api-contracts`; `fscp-core` validates primitives, `flora-messaging` maps; epoch store `flora-messaging`; маршрут: клиент → shell `/api/fscp/epoch-check` (auth/CSRF/rate-limit; bff/shell route table) → `flora-api` internal route | W2c2 |
| Bridge schema | SoT `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift; Rust — `flora-client-bridge-contracts`; host/ffi consumers; hand-written DTO запрещены | W0b/W9a |
| Gov Tier 1 | W8 start gate: route list recorded; signature waived 2026-11-26; до этого Gov announced | W8 |
| Hop budget | **Callback Next.js → shell selected (2026-11-12);** shell-prefetch не выбран; прямой `Next.js → flora-api` запрещён; числа — `budgets.md` | W0a/W7a |
| Stage 2A scope | **Full committed 2026-11-12:** retention review/collapse в per-route Stage 2B не применяются; W0a ратифицирует ADR-16 rev 20 + errata как запись решения | W0a |
| Stage 1 consumer | `/feed` — production-потребитель generated contracts; `/login` — auth/BFF smoke | W2a1 |
| Rev 20.6: ADR-10 | ADR-10 accepted (не waive) до `W7b2a2`/`W7a3`; замена — только superseding ADR с эквивалентной изоляцией | W0a item 31 |
| Rev 20.6: ADR-04 | ADR-04 accepted/waived до `W6b`; ADR-03 — только Desktop | W0a/W6b |
| Rev 20.6: W2c1a | Code SoT + shadow import `<origin>.shadow.v1`; production envelope write/legacy wipe — только `W2c2` после keyring/meta MAC + `FscpEpochCheck` | W2c1a/W2c2 |
| Rev 20.6: profile/key meta | `profile_id` per origin; `ClientStateKeyMeta` MAC включает `account_id`/`profile_id`; cross-account meta swap — fail closed | W0b/W2c2 |
| Rev 20.6: native media | `flora-api` native public `POST /media/sign`; media origin cookie-free; media-byte internal | W0a/W7a3/W9c2 |
| Rev 20.6: residual topology | После `W7c` Rust shell — единственная browser auth edge; Next.js — upstream renderer за shell; **superseded 2026-12-12:** Tier 2 non-chat — committed ([`ADR-29`](../adr/adr_29_client_end_state.md)); вне 0-TS DoD только Tier 3; `W7b2a1` — Tier 1 + Tier 2 | W7b2a1/W7c/W9e |
| Rev 20.6: StateKind registry | `tools/architecture.toml` `state_kinds` + CI uniqueness/owner | W0a item 24 |
| Rev 20.6: baseline/sign-off | Baseline rows 1–29 signed; named architect/security; `legacy_state_migration.md` sign-off | W0a/W0b |

## 11. Choices 2026-11-15 (rev 21.3 choices closure)

Закрывают открытые альтернативы W0a; product scope, волны и DoD не меняются. Ratification — [`w0a_decision_record.md`](w0a_decision_record.md) items 40–43.

### 11.1. Native token binding — DPoP (RFC 9449), ES256

**Решение:** единственный mechanism — **DPoP**: per-device асимметричный ключ **ES256** в OS secure store (Android Keystore/StrongBox, iOS Secure Enclave; non-exportable, не бэкапится). Каждый native public запрос несёт proof (`htm`/`htu`/`iat`/`jti`/`ath`; `typ=dpop+jwt`, `jwk`); refresh family привязан к thumbprint (`jkt`); plain Bearer отвергается. App attestation (Play Integrity/DeviceCheck) — optional issuance-time check, не binding; Desktop — DPoP only. Replay cache — in-memory per `jkt` (TTL ≥ 2× window), sticky-by-`jkt` при горизонтальном масштабировании; Redis на native hot path не вводится.

**Почему:** ES256 — единственный алгоритм с повсеместными hardware-backed non-exportable ключами на iOS/Android; DPoP sender-constrains и access, и refresh, работает без PKI и на Desktop. mTLS отклонён: per-device сертификаты, CA/CRL/OCSP и provisioning — несоразмерная цена для consumer-приложений. Attestation-only отклонён: point-in-time проверка не мешает replay украденного токена.

**Гейт:** W9c1 production — DPoP end-to-end + негативы (replay, wrong `htm`/`htu`/`ath`, key mismatch, stolen refresh без ключа, clock skew); до этого W9c1 — internal/TestFlight; W9c2 blocked. Canonical — [`token_lifecycle.md`](../security/token_lifecycle.md) §3.

### 11.2. Shell → `flora-api` service identity — short-lived service JWT

**Решение:** **EdDSA service JWT**, KMS-backed `kid` ring: `aud=flora-api-internal`, `sub=<shell instance>`, TTL ≤5 min, refresh на 50% TTL, overlap ≥ TTL + 60 s; private key не покидает KMS; revocation — `kid` retirement; shell-facing listener валидирует подпись/aud/exp; non-shell → 403/404; network allow-list — второй слой. mTLS — escalation trigger при появлении service mesh/SPIFFE, не сейчас.

**Почему:** переиспользует уже обязательные KMS/`kid`/overlap для `UpstreamContext` и media signing; не вводит CA/CRL; audience binding запрещает cross-use. Цена — KMS sign раз в ≤2.5 min на instance; KMS outage дольше TTL → fail closed (503), degradation matrix до W7a.

### 11.3. i18n SoT/codegen — ICU MessageFormat 1 subset

**Решение:** SoT — `i18n/<locale>/*.json`, **ICU MessageFormat 1 subset**: `plural`/`selectordinal` + placeholders; `select` — generated per-case keys + typed selector; числа/даты/валюты — platform formatters, не в каталоге; markup в сообщениях запрещён. Codegen: Rust typed keys + subset formatter в `flora-ui` (ICU4X или generated match arms), Android `strings.xml` + `plurals`, iOS `Localizable.strings` + `.stringsdict`; generated checked-in, ручные правки fail; fallback `ru → en`, missing key — build failure. Parity gate `i18n-parity`: en/ru/ar, plural categories zero/one/few/many/other, placeholders, RTL, long strings, fallback. Новый язык — full catalog + green parity + signed review (web + mobile + design).

**Почему:** ICU MF1 — стандарт для переводчиков и напрямую ложится на Android `plurals` и iOS `.stringsdict`; Fluent отклонён из-за слабого Kotlin/Swift tooling, ARB/`.strings` — из-за split SoT, строки через FFI — из-за native a11y/IME.

**Гейт:** W0a decision; W6b и W9a/M1 не стартуют без `i18n-parity`.

### 11.4. ADR-23 — accepted

**Решение:** [`ADR-23`](../adr/adr_23_framework_contingency.md) — `accepted` 2026-11-15 (errata to ADR-22): Leptos primary; Dioxus — contingency внутри Rust UI substrate; активация — только записанным framework-spike decision (hard fail Leptos); superseding ADR не требуется; один substrate в production; hard fail обоих — product ADR.

**Почему:** снимает неоднозначность статуса Dioxus до старта spike и сохраняет pre-approved путь на случай провала Leptos по CSP/TT/a11y/hydration, не вводя второй runtime.

## Что не делать

- Не запускать Leptos и Dioxus параллельно.
- Не делать OTA исполняемого wasm в v1.
- Не мигрировать `chat.cache`/`session.meta`.
- Не оставлять один статический media key.
- Не поддерживать §10.1/status matrix руками.
- Не дробить ADR-20 на пять ADR.
- Не принимать route list больше, чем capacity ревью/верификации.
- Не стартовать W0b без route list и execution plan.
- Не жертвовать verification ради скорости: скорость не приоритет.
