# Target v21.3 — one page

**2026-11-26 (директива пользователя):** implementation-first, без календарных дедлайнов; G2/P0-D13/P0-E3/ADR-04 закрыты или waived; production-гейты (P3-G, provisioning, canaries, W7c) — release-чеклист оператора. Реестр — [`human_gates_closure.md`](human_gates_closure.md).

**Статус:** target rev 21.3 = product decision 2026-11-14 + review closure 2026-11-14 + execution closure 2026-11-15: **Web/Gov — Leptos (Rust); Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core; Desktop shell — not developed, reserved; core — Rust everywhere.** ADR-18 (web) remains accepted; ADR-22 (platform UI substrates) accepted; ADR-19 superseded; ADR-17 deferred/reserved; ADR-23 framework contingency — accepted (2026-11-15). Stage 1/2A/2B scope, FSCP, contracts and security model unchanged. W0a/W0b gates сохраняются; W0b blocked until W0a entry checklist is closed.

**Ссылки:** accepted product ADR — [ADR-01](../adr/adr_01_web_substrate.md)/[ADR-18](../adr/adr_18_rust_web_ui_committed.md)/[ADR-22](../adr/adr_22_platform_ui_substrates.md)/[ADR-29](../adr/adr_29_client_end_state.md)/[ADR-21](../adr/adr_21_crypto_suite_pq_migration.md); статусы — [`status_matrix.md`](status_matrix.md); карта — [`next_architecture.md`](../../next_architecture.md); Stage 2B — [`stage2b_rust_ui.md`](stage2b_rust_ui.md); Desktop future — [`desktop_track.md`](desktop_track.md); client state — [`client_state_envelope.md`](../security/client_state_envelope.md); media — [`signed_urls.md`](../media/signed_urls.md); BFF — `artifacts/contracts/bff`; bridge — `artifacts/contracts/bridge`.

**Главное решение rev 21.2:** **Rust core везде; UI — per platform.** Web — Leptos + Rust DOM/SSR; Mobile — native Kotlin/Swift UI + Rust core; Desktop shell — не разрабатывается (FGCE engine/bindings существуют). TS/React UI уходит; Kotlin/Swift UI на Mobile — target, не residual. WebView/Tauri Mobile UI не используются. Mobile UI↔core — один FFI/bridge contract; `flora-client-ffi` — UI path; `flora-client-host` удалён. Первая ценность — Stage 1 + Stage 2A; Stage 2B — web; W9 — Mobile.

**Rev 21.2/21.3 baseline (product decision 2026-11-14 + execution closure 2026-11-15):** Web — Leptos committed (ADR-18); Mobile — native committed (ADR-22); Desktop shell — reserved (ADR-17 deferred); fscp/Stage 2A/W2d unchanged; `W2c1b` split: `W2c1b-security` after fallback window, `W2c1b-chat` after `W7b2a2`; mobile chat — native W9c2; TS/Expo removed at W9d/W9e; `products/fscp/ts` removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` at W9e; Next.js upstream read-only; token lifecycle — один владелец; FFI snapshot/resync.

**Rev 21.3 (execution + choices closure 2026-11-15):** ReplayStore (Redis, fail closed); `form_token` TTL 30/60 min + anonymous binding + idempotency; `fscp_fallback_disabled` + split `W2c1b-security`/`W2c1b-chat`; `ClientCacheSnapshot` — единственный client-side cache (dehydrated SSR snapshot; persisted projections — state, не cache), default for authenticated routes; ADR-23 (accepted) framework contingency; **choices: native DPoP (ES256), shell→`flora-api` short-lived service JWT, i18n ICU MF1**; upstream kill switch; wrap-nonce policy. Scope unchanged.

**Carried forward (rev 20.1–20.6):** auth edge cutover; `UpstreamContext`/`RenderContext`; DEK keyring; CSRF stable per session; media signing per media-owning module; `FscpEpochCheck`; bridge schema; callback hop; Gov Tier 1; FCS-2 direction; no-JS/SSR data-loading; CSP/TT; logout/isolation/epoch; W2c1a shadow import; W2c2 production gate.

**Execution premise (ADR-20 §1):** числа — FTE-недели как единицы сложности/проверки, не календарь; `±2×`. Реализация — ИИ-агентами; скорость не приоритет; главный дефицит — review/verification. W0a фиксирует execution plan (agent waves, review owner, verification/context budget) и committed route list Tier 1 или его cut; W0b без записи не стартует. Числа — `estimates.md`; Mobile native ×2 — rebaseline.

## 1. Что коммитим

**Stage 1 product** — contracts (`W2a1s` + `W2a1`) + BFF-lite (`W2b1`) + один consumer при текущем Next.js UI:

| Слой | Target |
| --- | --- |
| Сервер | `flora-api` browser-facing Bearer-only после W7a и browser-path isolated (separate hostname/port + no cookie/CORS + ingress allow-list); до W7a cookie-fallback — только shell-facing + isolation; BFF-lite в текущем Next.js-прокси (Stage 1/2A) |
| FSCP | `fscp-crypto` + `fscp-client` остаются TS до Stage 2A; **атомарный cutover `W1a+W1b+W2c1a`** — Stage 2A; `W2c1b-security` (non-chat) + `W2c1b-chat` — Stage 2B cleanup |
| Контракты | `flora-client-api-contracts` (generated API/SSR DTO) + `flora-client-bridge-contracts` (generated bridge DTO) + `flora-client-state` (envelope/key meta) + `flora-client-request` (request-building); checked-in codegen; **`/feed` — один TS-маршрут потребляет contracts уже в Stage 1; `/login` — auth/BFF smoke**; contract placement policy |
| BFF | `bff-contract` — schema/state machine; Next.js Stage 1/2A; Rust shell — Stage 2B parity |
| Web UI | Stage 1/2A — transitional Next.js/React; Stage 2B — Leptos committed |
| Mobile UI | Native Kotlin/Compose + Swift/SwiftUI committed (ADR-22); Expo/RN transitional до W9d |
| Auth edge | Один browser auth edge: Next.js в Stage 1/2A (transitional); Rust shell — Stage 2B committed |
| Session security | `__Host-` cookies, CSRF/Origin/Sec-Fetch-Site, **refresh rotation/reuse detection** (`flora-auth`) + network-retry idempotency по `jti`/server nonce, auth adversarial suite, CSP baseline, legacy cleanup |
| Состояние | `ClientStateEnvelope` schema + `aead`/nonce; **key meta аутентифицирована; AAD включает `account_id`/`profile_id`; KEK→DEK**; storage/key rotation — Stage 2A W2c2 |

**Stage 2A (full, committed 2026-11-12)** — Rust-домен за текущим Next.js UI:

| Слой | Target |
| --- | --- |
| FSCP | Rust SoT: `fscp-crypto` + `fscp-client` + `flora-client-fscp-state` (persistence `FscpState`), `W1a+W1b+W2c1a` — Stage 2A; `W2c1b-security` — non-chat TS removal after fallback window; `W2c1b-chat` — after `W7b2a2` (30-day canary + chat TS removal); Rust-генераторы векторов; `W2c1a` — минимальный `StateStore` + shadow import `<origin>.shadow.v1`; production import/write — `W2c2` после keyring/meta MAC + `FscpEpochCheck`; `W2c1b-chat` требует messaging origin + production web chat surface W7b2a2 |
| Транспорт | `W2a2`: REST/SSE/errors в `flora-client` + `flora-client-request` + `flora-client-web` профиль `core`; SSR — generated TS + thin fetch; `flora-client-http` — Stage 2B |
| Auth/session | `W2b2`: session state/2FA flow в `flora-client`; web — token-free, refresh — shell; native — core owns tokens via OS secure store |
| Storage | `W2c2`: `flora-client-state` (`ClientStateEnvelope` + `StateStore`/`MigrationRegistry`) + `flora-client-fscp-state`; key rotation KEK→DEK |
| Wasm | Stage 2A — route family (feed/messages), один client-domain артефакт (`core`/`fscp`) на route family; Stage 2B — shell и messaging `wasm-entry` — отдельные route groups/артефакты; `flora-client-web` — библиотека; production entry exports only facade; domain exports feature-gated; Tier 1 feature set — W0a |
| UI | Stage 1/2A — transitional Next.js/React; Stage 2B — Leptos committed; `flora-ui` + `flora-tokens`; JS — только glue; chat lists/organizer cache/mute/group preview — `flora-client-chat` (W2d committed); Stage 2A first consumer — `/feed` (`core`) + `/login` (auth/session); W2d — domain-only; production `/messages` — W7b2a2 |

**Крипто (FCS-2, v2, [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md) + [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md)).** `FCS-2` — `X25519+ML-KEM-768`, `Ed25519+ML-DSA-65`, `XChaCha20-Poly1305`, `Argon2id`, 24-словная recovery, `XChaCha` media, sender keys для групп (MLS — v2.1). FCS-2 — единственный suite после `FCS2-G2`; `FCS-1` retired, v1 write/read удаляются атомарно. Нормативная спека — [`fscp_v2.md`](../security/fscp_v2.md).

**Stage 2B (committed by ADR-18)** — Leptos web UI:

| Слой | Target |
| --- | --- |
| UI | Rust: Leptos primary; Dioxus only hard fail + explicit decision (ADR-20 §10); `apps/social_web/view`, `apps/gov_web/view`; `flora-ui` |
| Shell | Rust axum: `apps/_shared/server`; SSR/SEO/cookies/CSRF/CSP/прокси |
| Wasm | `apps/<App>/wasm-entry` (shell, non-chat) + messaging `wasm-entry` (`chat`) — отдельные `cdylib` route groups |
| Design | `design/*.json` → `flora-tokens` → Rust/CSS; W6b — critical path |
| Auth | Rust shell — единственная browser auth edge; Next.js — read-only upstream renderer с `UpstreamContext` (read-only) / form-scoped `RenderContext` / `/_internal/upstream/*`, без cookies/CSP/CSRF; session CSRF не покидает shell; KMS-backed key ring + Next.js public-key distribution; **callback hop selected; shell-prefetch not selected**; прямой `Next.js → flora-api` запрещён; W7a rollback — previous Next.js front-door + cookie/CSRF fixture; Next.js удаляется per-route |
| Residual routes | После `W7c` Next.js, если остаётся для Tier 3, — read-only upstream renderer за Rust shell, не второй shell; Tier 2 non-chat — в 0-TS DoD (2026-12-12, [ADR-29](../adr/adr_29_client_end_state.md)); Tier 3 — вне DoD; `W7b2a1` — Tier 1 + Tier 2; visual parity + trellis gates |
| JS | Только wasm loader, SW, browser adapters, generated bindings; бюджет — `budgets.md` |
| Гейты | G1 SSR / G2 hydrated — quality gates; провал — capped remediation, не возврат TS UI |

**Mobile (committed by ADR-22)** — native UI + Rust core:

| Слой | Target |
| --- | --- |
| UI | Native: Kotlin/Compose (Android), Swift/SwiftUI (iOS); `apps/mobile/android`/`ios`; `flora-tokens` Kotlin/Swift; no WebView/Tauri |
| Host | `apps/mobile/host` — Kotlin/Swift host glue: lifecycle, permissions, camera, push, audio, files, secure storage, background, packaging; no UI screens |
| Core | `flora-client-ffi` — native core/auth/session/fscp/state + background; UI не видит токены/ключи; `flora-client-native`; `TokenStore`/`SessionTransport`; FFI critical/droppable + snapshot/resync |
| Bridge | `artifacts/contracts/bridge` — SoT; FFI — единственный транспорт; generated Rust/Kotlin/Swift/TS; `flora-client-bridge-contracts`; bounded queue/backpressure/cancel; critical kinds non-droppable; `state.snapshot`/resync; `bridge_abi_version`/`ui_build_id` |
| Гейты | M1 native shell + 2–3 screens/a11y/IME; M2 full route list/INP/startup/memory/store |
| Chat | `W9c2` — native UI (W2d committed) |
| Media | native `POST /media/sign` (Bearer/rate-limit/access); media origin cookie-free; media-byte internal; `media-signing-contracts` — W2a1s |

## 2. Что не коммитим

| Ветка | Статус |
| --- | --- |
| W2d (chat/economy/personhood/frc-i mirrors) | **Committed by product decision 2026-11-12.** `flora-client-chat` + `chat` profile входят в target; **W2d — domain-only, production chat surface — W7b2a2; Mobile chat — native W9c2**; `products/fscp/ts` removed at `W2c1b-security`; `@flora/client-core`/`packages/flora_design` at W9e only when no supported residual consumer; residual отсутствует для committed route list |
| Desktop / Track B | **Not developed (ADR-22).** Reserved shells — `apps/social_desktop` + `apps/gov_desktop` (README-only); Desktop-крейты/волны не создаются; `desktop_track.md` — future reference; запуск — new ADR after W7c/W9e |
| WebView/Tauri Mobile UI | **Не входят (ADR-22).** Mobile UI — native; смена — superseding ADR |
| Expo/RN в Mobile | Transitional до `W9d`; заменяется native UI + Rust core; TS/Expo удаляются |
| `flora-web` | не вводится; композиция — `apps/social_web`/`apps/gov_web` |

## 2.1. Pre-execution gates (ADR-20 + rev 21.2 errata)

[`ADR-20`](../adr/adr_20_pre_execution_closure.md) (`accepted` 2026-11-12, W0a) закрывает разрывы перед исполнением; committed scope не меняется; rev 21.2 заменяет Mobile IPC/UI-substrate и уточняет upstream/token/FFI/backup границы.

| Решение | Норма |
| --- | --- |
| Artifact | Web: shell (non-chat) и messaging (`chat`) — отдельные wasm-артефакты на route group; страница грузит один; production entry exports only facade. Mobile: wasm UI отсутствует. |
| Mobile IPC | Один host-neutral bridge contract; FFI — единственный транспорт; generated Kotlin/Swift/Rust; `flora-client-ffi` — UI path + background; `flora-client-bridge-contracts`; `bridge_abi_version`/`ui_build_id`; no WebView/Tauri |
| Gates | G1/G2 — web a11y/IME/SEO; M1/M2 — native device a11y/IME/performance/store; perf — отдельно; W7b2a2/W9c2 не стартуют без гейта |
| Migration | `W2c1a`: critical TS ratchet/session/key-backup → `<origin>.shadow.v1` + минимальный `StateStore`; **production import/write/legacy wipe — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`**; иначе re-unlock + key-backup restore; молчаливый reset запрещён |
| Mobile security | OS keystore/secure enclave; app sandbox; no WebView for user content; deep link/intent validation; markdown allowlist-sanitizer; FFI payload validation; no secrets in UI; wipe on logout |
| No-JS | Gov/public без wasm; wasm — enhancement |
| SSR data | authenticated — buffered SSR + snapshot; public/SEO — streaming opt-in без snapshot |
| Remediation | ≤2 цикла на гейт, затем продуктовое решение |
| Execution | AI-implemented; speed not priority; W0a фиксирует agent waves/review/verification; Tier 1 route list |
| Route list | Web Tier 1 — recorded; signature waived 2026-11-26; Tier 2 non-chat — committed 2026-12-12, входит в W7c 0-TS DoD; Tier 3 Web — deferred; Gov Tier 1 — recorded; signature waived 2026-11-26; Mobile route list — recorded at W9 start (47 файлов, включая auxiliary; signature waived 2026-12-09) |
| Rev 21.2: UI substrates | Web — Leptos; Mobile — native; Desktop shell — reserved; 0 TS; Kotlin/Swift UI — target Mobile; Next.js upstream — read-only |
| Rev 20.1: auth/entry | Rust shell front-door; Next.js upstream `UpstreamContext` + `RenderContext`; production entry exports only facade; Mobile — native app + FFI |
| Rev 20.1: state/crypto | DEK per kind + keyring meta per kind; FCS-2 — отдельный `P-FCS2`; FCS-1 retired by ADR-26; ML-KEM/ML-DSA — FCS-2 core |
| Rev 20.1: ownership/security | bff behavior vs shell wire; no-JS proactive refresh; CSP `style-src-attr 'none'` + TT; UI sub-budget; bridge logout; `flora-api` separate endpoint; FSCP epoch check |

## 3. Инварианты

1. **UI-субстрат — per platform.** Web/Gov — Leptos (Rust); Mobile — native Kotlin/Compose + Swift/SwiftUI; Desktop — reserved, not developed. Домен — Rust на всех; Stage 2A Next.js — transitional.
2. **TS/React UI уходит; Kotlin/Swift UI — target Mobile.** В Web/Gov нет hand-written TS/React UI для committed route list; в Mobile нет TS/Expo после W9d; Kotlin/Swift UI-экраны разрешены и обязательны. TS — только generated bindings, JS loader/SW, browser adapters, tests, tooling.
3. **Один browser auth edge.** В production — либо Next.js (Stage 1/2A transitional), либо Rust shell (Stage 2B committed); вторая поверхность shadow-only/render upstream без cookies/CSP/CSRF. Next.js upstream — read-only; мутации только shell.
4. **Один BFF-контракт.** Cookie/CSRF/refresh/401/SSE/logout задаются `bff-contract`; Next.js и Rust shell проходят одни fixtures.
5. **Один писатель DTO.**
6. **Один wasm-артефакт на route group (web).** Stage 2A — route family (feed/messages), client-domain артефакт; Stage 2B — shell (non-chat) и messaging (`chat`) — отдельные `wasm-entry`; Mobile wasm UI отсутствует.
7. **FSCP state.** `fscp-client` не зависит от `flora-client`; `FscpInput { now, rng }`; persistence — `flora-client-fscp-state`; `flora-client-chat` — W2d UX/cache.
8. **Mobile UI↔core — один FFI/bridge contract.** UI не получает токены/ключи; bridge DTO генерируются; второй contract запрещён; critical kinds non-droppable; `state.snapshot`/resync.
9. **CSP styles.** `style-src` nonce/hash + `style-src-attr 'none'`; inline styles запрещены; `data:` в `img-src` для user content запрещён.
10. **Envelope + key rotation.** `ClientStateEnvelope` с `key_id`/`aead`/nonce; AAD с `account_id`/`profile_id`; KEK→DEK; монотонный `revision`; key meta MAC; cross-account swap fail closed; web KEK rotation — dedicated Worker + terminate, no zeroize claim.
11. **Media signed URL.** Отдельный media origin, short-lived signed URL; URL — bearer-capability; `uid` — claim; media-cookie не выпускается; native — `POST /media/sign`.
12. **Contract placement.** Host-neutral — `libs/*`; wire/domain — `products/*/crates/*-contracts`; generated shell/BFF/bridge schemas — `artifacts/contracts`; `apps/_shared` — только host.
13. **Статус — часть контракта.** `committed` только для accepted ADR; proposed не выдаётся за current; смена UI-субстрата/Desktop — superseding ADR.
14. **Числа — только в источниках.** Бюджеты — `budgets.md`; оценки — `estimates.md`; LOC/import — `metrics.md`.
15. **Desktop — reserved.** Не разрабатывается; reserved shells — `apps/social_desktop`/`apps/gov_desktop` (README-only); крейты/волны не создаются; запуск — new ADR after W7c/W9e.
16. **Full web + Mobile — цена.** Web + Mobile — конверт; native ×2 требует rebaseline; числа — `estimates.md`; execution premise — ADR-20 §1.
17. **Крипто-suite FCS-2.** Гибрид обязателен; downgrade запрещён; `AES-256-GCM` только web at-rest; FCS-1 retired (v1 write/read cut на `FCS2-G2`); v2 — ADR-21 + ADR-26.
18. **Route group.** Web deployment entry, обслуживаемый одним `wasm-entry`; Stage 2A — route family, Stage 2B — shell + messaging отдельные route groups; Mobile route group — native app module.
19. **Token lifecycle — один владелец на платформу.** Web — `__Host-` cookies + shell refresh; `flora-client` web token-free; native — core + OS secure store; `TokenStore`/`SessionTransport`; второй refresh запрещён.
20. **Next.js upstream — read-only.** `UpstreamContext` — только `GET`/`HEAD`/`OPTIONS`; мутации только shell; `RenderContext` — form-scoped single-use token; session CSRF не покидает shell; header strip.
21. **FFI delivery — critical events без drop.** Session/auth/state/chat state/key lifecycle не дропаются; droppable — счётчики; `state.snapshot`/resync; `generation`.
22. **Backup — RPO и restore drill.** W0a фиксирует key-backup cadence/RPO; last-backup UX; restore drill со stale/offline backup; production envelope write gate включает RPO.

## 4. Порядок

```mermaid
flowchart TB
    W0a["W0a: ADR-22 + ADR-18/20 + route list + resourcing + bff-contract + security fixes"] --> W0b["W0b: Stage 1/2A каркасы + contracts + flora-client-web + bff-contract"]
    W0b --> S1["Stage 1: W2a1s + W2a1 + W2b1 (contracts + BFF + consumer)"]
    S1 --> S2A["Stage 2A: W1a + W1b + W2c1a + W2a2 + W2b2 + W2c2"]
    S2A --> TS["Transitional Next.js UI + Rust domain"]
    TS --> S2B["Stage 2B: W6b → W7a → W7b2a1 → W7b2a2"]
    S2A -->|TS fallback live| CSEC["W2c1b-security: non-chat TS removal after fallback window"]
    S2B --> C["W2c1b-chat: 30-day canary + chat TS removal after W7b2a2"]
    CSEC --> W7c["W7c (after W7b2b): full inventory (Tier 1 + Tier 2 + chat); TS UI removed"]
    C --> W7c
    W0b -->|committed 2026-11-12| W2d[W2d domain mirrors, no production chat]
    W2d -->|domain| S2B
    S2A -->|ADR-22 committed| W9[Mobile native UI W9a–W9e]
    W9 --> M1[M1 native shell + 2–3 screens]
    M1 --> M2[M2 full route list + store]
```

Stage 1 + Stage 2A + Stage 2B + Mobile + W2d/chat — committed target; Desktop — not developed. G1/G2/M1/M2 — quality gates с capped remediation (≤2 цикла, ADR-20): провал ведёт к capped remediation/route-list cut, не к возврату TS/WebView. `W2c1a` (Stage 2A) — code SoT cutover + shadow import `<origin>.shadow.v1` с живым TS fallback; **production envelope write — после `W2c2` keyring/meta MAC + `FscpEpochCheck`**; `W2c1b-security` — non-chat TS removal after fallback window; `W2c1b-chat` — 30-day canary после `W7b2a2`, удаление chat TS crypto/FSM, обязательное условие `W7c`; **W2d — domain-only, production web chat — W7b2a2; mobile chat — W9c2**. Next.js/React — transitional до `W7c`/`W8` для полного web-инвентаря (Tier 1 + Tier 2 + chat; user decision 2026-12-12); Tier 3 — вне 0-TS DoD; Expo/RN — до `W9d`. Visual parity — [`visual_parity.md`](visual_parity.md).

## 5. Ссылки

| Тема | Документ |
| --- | --- |
| Target rev 21.3 | [`ADR-22`](../adr/adr_22_platform_ui_substrates.md) |
| Pre-execution closure | [`ADR-20`](../adr/adr_20_pre_execution_closure.md) |
| W0a decisions | [`pre_execution_decisions.md`](pre_execution_decisions.md) |
| Committed route list | [`committed_routes.md`](committed_routes.md) |
| Rust web UI committed | [`ADR-18`](../adr/adr_18_rust_web_ui_committed.md) |
| Mobile native UI committed | [`ADR-22`](../adr/adr_22_platform_ui_substrates.md) |
| Framework contingency (accepted) | [`ADR-23`](../adr/adr_23_framework_contingency.md) |
| Desktop — deferred/reserved | [`ADR-17`](../adr/adr_17_desktop_product_start.md) |
| Детальная карта | [`next_architecture.md`](../../next_architecture.md) |
| Stage 2B Rust web UI | [`stage2b_rust_ui.md`](stage2b_rust_ui.md) |
| Desktop future reference | [`desktop_track.md`](desktop_track.md) |
| Волны, проверки, риски | [`transition.md`](transition.md) |
| Статусы | [`status_matrix.md`](status_matrix.md) |
| Оценки | [`estimates.md`](estimates.md) |
| Бюджеты | [`budgets.md`](../perf/budgets.md) |
| LOC/import-срез | [`metrics.md`](metrics.md) |
| Client state envelope + key rotation | [`client_state_envelope.md`](../security/client_state_envelope.md) |
| Web upstream trust | [`web_upstream_trust.md`](../security/web_upstream_trust.md) |
| Origin bridge | [`origin_bridge.md`](../security/origin_bridge.md) |
| CSP/origin matrix | [`csp.md`](../security/csp.md) |
| FFI ABI | [`ffi_abi.md`](../security/ffi_abi.md) |
| Token lifecycle | [`token_lifecycle.md`](../security/token_lifecycle.md) |
| Legacy state migration | [`legacy_state_migration.md`](../security/legacy_state_migration.md) |
| ADR-02 — superseded by ADR-19 → ADR-22 | [`ADR-02`](../adr/adr_02_mobile_ui.md) |
| Media origin + signed URLs | [`signed_urls.md`](../media/signed_urls.md) |
| Crypto suite FCS-2 | [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md), [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) |
