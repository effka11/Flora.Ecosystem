# ADR-16 — Target v20: Stage 1 + Stage 2A + Stage 2B + Mobile committed, Desktop separated

- Статус: `accepted` (2026-11-12, W0a; user directive; record — [`w0a-decision-record.md`](../plan/w0a-decision-record.md))
- Дата: 2026-11-10
- Ревизия: rev 20 (2026-11-11) — **Mobile UI — Rust (ADR-19):** Rust UI в system WebView + native Rust core; Kotlin/Swift — thin host glue; W9a–W9e committed; M1/M2 — quality gates. Rev 19: Stage 1 = contracts + BFF + один TS consumer (`W2a1+W2b1`); **Stage 2A = Rust-домен за TS/React UI** (`W1a+W1b+W2c1+W2a2+W2b2+W2c2`) — committed target; **Stage 2B = Rust web UI + `flora-client-http`** (`W7a`–`W8` + `W6b`) — **committed by ADR-18**; Desktop — announced product (ADR-17); `bff-contract`; `FscpInput { now, rng }`; **`flora-client-request` + `flora-client-fscp-state`**; envelope `aead` (nonce length derived) + key-meta auth + `account_id` + KEK→DEK; CSP `data:`/COEP; crate split; `metrics.md`. **Rev 18** закрыл швы ревью rev 17; **Rev 19** делает Rust UI committed (ADR-18) и переводит G1/G2 в quality gates.

> **Rev 21 note (2026-11-14):** Mobile UI substrate заменён: native Kotlin/Compose + Swift/SwiftUI + Rust core ([`ADR-22`](ADR-22-platform-ui-substrates.md)); ADR-19 superseded; Desktop — not developed/reserved (ADR-17 deferred). Stage 1/2A/2B scope, FSCP, contracts и security model сохраняются. Пункты §1 Mobile и §2 Mobile (`Rust UI`, `Tauri 2 Mobile`, `flora-client-host`) — historical; читать их как superseded ADR-22.
- Владелец: архитектор экосистемы совместно с владельцами Web, Mobile и безопасности
- Amends (частично): [`ADR-00`](ADR-00-program-premise.md) (Stage 1/2A scope, goal (a)), [`ADR-01`](ADR-01-web-substrate.md) (UI wasm composition), [`ADR-02`](ADR-02-mobile-ui.md) (Mobile UI substrate — ADR-19), [`ADR-03`](ADR-03-engine-seam.md) (Track B placement), [`ADR-08`](ADR-08-stage2-scope.md) (commitment boundary), [`ADR-09`](ADR-09-stage1-scope.md) (1a/1b-shell/W2d), [`ADR-11`](ADR-11-stage2-pilot.md) (Stage 2B as R&D), [`ADR-12`](ADR-12-track-b-seam.md) (Track B separated), [`ADR-13`](ADR-13-stage2-resequencing.md) (W6b/flora-ui sequencing), [`ADR-14`](ADR-14-web-single-substrate.md) (view-id/hydration), [`ADR-15`](ADR-15-target-v13-closure.md) (seam closure), [`ADR-18`](ADR-18-rust-web-ui-committed.md) (Rust UI committed)
- Читается вместе с: [`ADR-17`](ADR-17-desktop-product-start.md) (Desktop — deferred/reserved), [`ADR-22`](ADR-22-platform-ui-substrates.md) (Mobile native + Rust core; ADR-19 superseded)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §0, §1, §3–§10, §14–§15; [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md), [`desktop-track.md`](../plan/desktop-track.md), [`transition.md`](../plan/transition.md), [`client-state-envelope.md`](../security/client-state-envelope.md), [`signed-urls.md`](../media/signed-urls.md)

## Контекст

Независимое ревью ревизии 13 по шести осям (простота, чистота, оптимизация, расширяемость, читаемость, безопасность) подтвердило направление (DOM web, Rust-домен, один auth edge, FSCP как чистая FSM), но выявило семь незакрытых мест:

1. **Target описывает больше, чем коммитит.** Ревизия 13 оставляет развёрнутый Track B (FGT, `fgui` min/full, `ui-driver`, `fgce-adapter`, `text-adapter`, `canvas-ui`, a11y, golden frame) в документе, который `ADR-15` §11 требует свести к committed web + одной conditional-ссылке. Нарушен `INV-11`.
2. **Цель (a) не сходится с W2d.** W7c требует 0 hand-written TS в `apps/Web`, но chat/`flora-client-chat` — W2d, который на момент rev 20 был помечен deferred. Снято rev 20.4: W2d committed 2026-11-12.
3. **UI wasm и client wasm не разделены.** Track A-UI (Leptos/Dioxus) компилируется в wasm, а `flora-client-web` назван единственным wasm-bindgen-входом. Не определено, один артефакт или два; бюджет считает только `fscp`/`core`/`chat`.
4. **Hydration зависит от Track B-типа.** `data-flora-id` берётся из `NodeId`, но `NodeId` живёт в `flora-ui-contracts::canvas`, который Track A не компилирует.
5. **`ViewRenderer` принадлежит HTTP-крейту.** App view реализует trait из `apps/_shared/server` и зависит от HTTP/cookies/CSP-пайплайна.
6. **W6b/`flora-ui` не сходится по времени.** W7b1-ssr (G1) требует `flora-ui`, а `apps/_shared/ui` создаётся в W6b после G2; W0b его не создаёт.
7. **Security/robustness-швы.** `ClientStateEnvelope` не задаёт nonce/rotation/revision; CSP `style-src 'self'` конфликтует с inline styles фреймворка; frame transaction без retry bound.

Дополнительно: оценки дублируются в §11, `ADR-08` (accepted) и `ADR-14/15` (proposed) остаются в живом противоречии, а `flora-client-contracts` растёт как единый контрактный крейт.

**Ревизия 15** применяет независимое ревью ревизии 14 и закрывает восемь мест: (1) Stage 1 содержит `W1b`/`W2a2`/`flora-client-http` без production-потребителя; (2) Stage 1a wasm-crypto — half-measure без security-границы; (3) не назван крейт-композитор единственного wasm-артефакта; (4) контракты размазаны и `apps/_shared` стал bucket; (5) нет functional peer policy и product card `Flora.Client`; (6) cross-route transfer не бюджетируется; (7) key rotation не имеет state machine; (8) media auth/inline противоречивы. Решение — сохранить Stage 1 product как минимум, перенести FSM/транспорт в Stage 2 и закрыть швы явными контрактами.

**Ревизия 16** применяет решения по ревью ревизии 15: Stage 1 сокращён до contracts+BFF; crypto-only half-migration удалён — FSCP cutover (`W1a+W1b+W2c1`) становится одним атомарным срезом; Stage 2 сведён к одному vertical slice; Desktop официально анонсирован (ADR-17); добавлены `bff-contract`, `FscpInput { now, rng }`, envelope `aead`/`nonce_len`, CSP `data:`/COEP fixes, split `flora-client-api-contracts`/`flora-client-state`, `libs/fgui`/`fgm`/`fgfx`/`a11y`, W1b параллельно G1/G2, `metrics.md`.

**Ревизия 17** применяет независимое ревью rev 16 по шести осям. Главный вывод: ценность Rust-домена была отложена в gated Stage 2, а самый дорогой/рискованный кусок (Rust-UI на web) объявлен целью. Решение — вернуть accepted ADR-00 variant B: **Rust-домен первым, Rust-UI — опцией**. Stage 2A (`W1a+W1b+W2c1+W2a2+W2b2+W2c2`) становится committed target за текущим TS/React UI; Stage 2B (`W7a`–`W8`, `W6b`, `wasm-entry`, Rust DOM/SSR/hydration) — conditional, только по named requirement + framework/a11y/i18n/design-system spike + G1/G2. Web UI остаётся TS/React; `flora-client-web` — wasm-bindgen-библиотека; `wasm-entry` UI+domain — только Stage 2B. Security fixes: key meta MAC/AEAD, media `user_id` binding, refresh network-retry grace, layout invalidation, per-route wasm decision. Детали — [`next-architecture.md`](../../next-architecture.md), [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md), [`transition.md`](../plan/transition.md).

**Ревизия 18** применяет независимое ревью rev 17. Направление сохранено, закрыты исполнимые швы: (1) Stage 1 contracts получают один production-потребитель; (2) Stage 2A SSR — generated TS contracts + thin fetch, `flora-client-http` перенесён в Stage 2B, Rust в Next.js SSR не исполняется; (3) persistence `FscpState` — `flora-client-fscp-state` в Stage 2A; (4) `flora-client-request` — единый request-builder; (5) envelope: `Aead`/`Mac` traits, WebCrypto non-extractable на web, RustCrypto на native, `account_id` в AAD, KEK→DEK; (6) media signed URL — bearer-capability, signing key в `flora-api`; (7) refresh idempotency — `jti` + server `retry_nonce`, не client `request_id`; (8) `W2c1` — две фазы (`W2c1a` cutover + TS fallback, `W2c1b` удаление TS); (9) один client-domain wasm-артефакт на route group в Stage 2A, route-group — Stage 2B; (10) бюджет `fscp`. Детали — [`next-architecture.md`](../../next-architecture.md), [`transition.md`](../plan/transition.md), [`budgets.md`](../perf/budgets.md).

**Ревизия 19** применяет продуктовое решение: **Web/Gov UI — Rust, TS/React UI уходит; JS — только glue.** [`ADR-18`](ADR-18-rust-web-ui-committed.md) делает Stage 2B committed; `ADR-01` становится `accepted` (Leptos primary, Dioxus fallback); G1/G2 — quality gates, не commit gates. `flora-ui`/`flora-tokens`/`design/*.json` — critical path; Next.js — transitional до `W7c`/`W8`; Mobile native UI + Rust core остаётся отдельным решением. Оценка full web — 83–131 инж.-нед. без W2d; это осознанная цена.

**Ревизия 20** применяет требование «целиком Rust» к Mobile. [`ADR-19`](ADR-19-rust-mobile-ui.md) делает Mobile UI **Rust**: Leptos/Dioxus в system WebView + native Rust core `flora-client-ffi`; Kotlin/Swift — только тонкий host-glue; `flora-client-host` — bridge UI → core; W9a–W9e committed; M1/M2 — quality gates. `ADR-02` в части UI substrate — superseded; FFI event/command model сохраняется. Full web + Mobile — 133–211 инж.-нед. без W2d (числа — [`estimates.md`](../plan/estimates.md)).

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить ревизию 16 | Минимум правок | Rust-домен остаётся в gated Stage 2; Rust-UI — цель; ценность отложена; dual auth edge и Rust SSR в committed path |
| B. Stage 1 + Stage 2A committed, Stage 2B conditional, Track B — отдельный план | Ценность Rust-домена приходит раньше; Rust-UI — опция; committed web проще; security/contracts сохраняются | Stage 2B становится опцией; нужны правки ADR/документа; цель (a) не достигается без Stage 2B |
| C. Полный отказ от Rust-домена | Минимальная стоимость | Не выполняет ADR-05 (FSCP SoT Rust), оставляет дубль FSCP и дрейф контрактов |

Принимается **вариант B**; [`ADR-18`](ADR-18-rust-web-ui-committed.md) переводит Stage 2B из conditional в committed.

## Решение

### 1. Target = Stage 1 + Stage 2A + Stage 2B + Mobile

- **Stage 1 product:** contracts (`W2a1`), BFF-lite (`W2b1`) + текущий TS/React UI; `bff-contract`, `__Host-` cookies, CSRF, refresh rotation, CSP baseline. **Contracts получают один production-потребитель в TS UI уже в Stage 1 — `/feed`; `/login` — auth/BFF smoke.** Wasm нет; FSCP остаётся TS и заморожен.
  - **Rev 21.2 errata:** Stage 1 waves — `W2a1s+W2a1+W2b1`; `W2a1s` — Social-owned server prerequisite (auth/epoch DTO, `media-signing-contracts`, internal/native routes); оценка входит в `W2a1` ([`estimates.md`](../plan/estimates.md)).
- **Stage 2A (committed target):** Rust-домен клиента — `W1a+W1b+W2c1` атомарный FSCP-cutover + `W2a2` транспорт + `W2b2` auth/session + `W2c2` storage; `flora-client-fscp-state` — persistence `FscpState`; UI остаётся TS/React; SSR — generated TS contracts + thin fetch; `flora-client-web` — wasm-bindgen-библиотека, один client-domain wasm-артефакт на route group; `flora-client-request` — единый request-builder. First consumer — текущий TS chat UI через `fscp`-профиль. `flora-client-http` в Stage 2A не входит.
- **Stage 2B (committed by ADR-18):** Rust web UI (`W7a`–`W8`, `W6b`, `wasm-entry`, Rust DOM/SSR/hydration) + `flora-client-http` для Rust shell. Цель (a) «0 hand-written TS в `apps/Web`/`apps/Gov`» — **committed для committed route list**; Stage 2A сохраняет TS-presentation как переходный слой. Framework — Leptos primary, Dioxus fallback; JS — только glue.
- **Mobile (committed by ADR-19):** Rust UI (Leptos/Dioxus в system WebView) + native Rust core `flora-client-ffi`; Kotlin/Swift — thin host-glue; `flora-client-host` — bridge UI → core; W9a–W9e; M1/M2 — quality gates. Chat — только при committed W2d.
- Stage 1/2A не переписывают UI; Stage 2B — committed. G1/G2 — quality gates: провал ведёт к capped remediation, а не к возврату TS UI. Stop — только superseding ADR.

### 2. Stage 2A committed, Stage 2B committed, Mobile committed

- **Stage 2A** — `W1a+W1b+W2c1` один атомарный FSCP-cutover в две фазы: `W2c1a` — SoT на Rust + TS fallback-флаг + минимальный `StateStore` + legacy import; `W2c1b` — после canary + релиза удаление TS и feature-disable вместо kill-switch; `W2c1b` требует messaging origin + chat production consumer. `W2a2/W2b2/W2c2` — Stage 2A, потребляются текущим TS UI; G1/G2 к Stage 2A не относятся. W1b стартует после W1a.
- **Stage 2A не дефандируется** без superseding ADR; Stage 1 — minimum viable outcome, не альтернативный default.
- **Stage 2B** — committed: G1 (`W7b1-ssr`) и G2 (`W7b1-hydrated`); W7a требует Stage 2A + W2b1; W7b2a/W7b2b–W8 — после G2; W6b — critical path до W7b2a. Провал G1/G2 — capped remediation, не возврат TS UI. Stop — только superseding ADR.
- `W2d` (chat/economy/personhood/frc-i) — **committed by product decision 2026-11-12**; chat-профиль `flora-client-web` и `flora-client-chat` входят в committed scope; **W2d — domain-only; production chat surface — W7b2a2** (см. Rev 20.5 errata).
- **Mobile** — committed by ADR-19: W9a–W9e, Rust UI + native core, host bridge; M1 (`W9c1`) и M2 (`W9c2`–`W9d`) — quality gates. Провал — capped remediation, не возврат к native UI; stop — только superseding ADR. `W9c2` messages — committed (W2d committed); Tauri 2 Mobile primary, custom host fallback.

### 3. Track B — Desktop product, отдельный план

- **Desktop официально анонсирован как продукт, разработка начата (ADR-17).** Детали Track B (FGCE поверхность, FGT, `fgui` min/full, `ui-driver`, `fgce-adapter`, `text-adapter`, `canvas-ui`, a11y, frame order) живут в [`documents/plan/desktop-track.md`](../plan/desktop-track.md).
- В target остаются продуктовая карточка Desktop, инварианты Track B и одна ссылка. W6 — validation spike, product cutover — после named сценария и отдельного решения; ADR-03/ADR-12 остаются proposed.
- Web-target не содержит canvas-островов, island runtime и Track B-крейтов; Desktop не блокирует web G1/G2.

### 4. Goal (a) и W2d

- `chat` входит в цель (a): W2d committed by product decision 2026-11-12 как часть Stage 2B `W7b2a`.
- Цель (a) распространяется на полный committed route list, включая `/messages`; residual отсутствует.
- Формулировка «0 hand-written TS во всём `apps/Web`» действует для полного committed route list после `W7c`; Stage 2A TS-presentation — переходная и удаляется per-route.

### 5. Client-domain wasm; Stage 2A UI — TS transitional; Stage 2B — Rust UI committed

- **Stage 2A:** route group грузит **один client-domain wasm-артефакт** (`core`/`fscp`); приложение может собрать несколько route-group артефактов; UI — TS/React (transitional); `flora-client-web` — wasm-bindgen-библиотека с профилями `core`/`fscp`/`chat`; `chat` — только W2d; `fscp` включает `fscp-client` + `flora-client-fscp-state`. Второй артефакт на странице запрещён. **Domain wasm-bindgen exports — feature-gated; production `wasm-entry` exports only entry facade (ADR-20).**
- **Stage 2B (committed):** Rust UI (Leptos — product preference; Dioxus — только hard fail + explicit decision) и клиентский домен компилируются в **один** wasm-артефакт route group; артефакт собирает `apps/<App>/wasm-entry` — единственный `cdylib`; `flora-client-web` остаётся библиотекой. Второй артефакт — только новым ADR.
  - **Rev 21.2 errata:** shell (non-chat) и messaging origin (`chat`) — отдельные route groups/артефакты; один `cdylib` — на route group. Messaging origin авторизован ADR-10/W7b2a2.
- Бюджет Stage 2A — client-domain модуль (size/startup/INP); Stage 2B — route group total (UI+client+loader) и cross-route transfer. Числа — `budgets.md`.
- Вариант двух артефактов (UI hydrator + client runtime) — только новым ADR с явным JS-мостом и раздельными бюджетами.

### 6. `view-id`: один `NodeId` для Desktop и Stage 2B hydration

- `NodeId` переезжает в host-neutral `libs/view-id`; `flora-ui-contracts` реэкспортирует его для Track B.
- **Stage 2B:** `data-flora-id` в SSR эмитится из `view-id::NodeId`; Rust Track A не компилирует `flora-ui-contracts` (Desktop-only). Stage 2A TS/React — transitional и тоже не компилирует Desktop-контракты.
- `data-flora-id` ставится только на hydration roots и интерактивные узлы; полный per-node id — только по измеренной необходимости.

### 7. `render-contracts`: `ViewRenderer` вне HTTP-крейта (Stage 2B)

- Trait `ViewRenderer` переезжает в host-neutral `libs/render-contracts`; используется только Stage 2B Rust shell/app view.
- `apps/_shared/server` и app view зависят от `libs/render-contracts`; app view не зависит от HTTP/cookies/CSP-крейта.
- `apps/_shared/server` остаётся владельцем HTTP/SSR-пайплайна; app view по-прежнему не читает cookies и не ставит заголовки.
- `apps/_shared` держит только host-адаптеры/UI/drivers; контракты — в `libs/*`, `products/*/crates/*-contracts`, `artifacts/contracts`.

### 8. W6b/`flora-ui` — committed critical path

- Committed web — Rust UI; TS/CSS design system остаётся только визуальным reference, не runtime.
- Минимальный Rust `apps/_shared/ui` scaffold (токены, grid, базовые компоненты, ARIA) создаётся до `W7b1-ssr`; W6b завершает design-SoT и полный component set до `W7b2a`.
- `flora-tokens`-пайплайн подключается в W6b; parity CSS ↔ Rust ↔ TS — только на генерируемом.

### 9. Envelope: nonce, rotation, revision

- `ClientStateEnvelope { version, kind, revision, key_id, aead, nonce, ciphertext }`; `kind` — namespaced `StateKind` (доменные крейты владеют kind-константами); nonce — CSPRNG на каждую запись; AES-GCM — 12-byte nonce, XChaCha20-Poly1305 — 24-byte; `aead` фиксирует алгоритм и длину nonce.
- **Ключи — KEK→DEK:** KEK из Argon2id/OS keystore оборачивает DEK; `key_id` — DEK; DEK шифрует envelope; `ClientStateKeyMeta` хранит `kek_id`, wrapped DEK и MAC.
- **AEAD/MAC через адаптер:** `Aead`/`Mac` traits; web — WebCrypto с non-extractable `CryptoKey`; native — RustCrypto; `flora-client-state` не видит raw key bytes.
- Для AES-GCM задаётся hard limit encryptions на DEK и ротация до исчерпания; для XChaCha20-Poly1305 — тот же инвариант уникальности.
- AAD — length-prefixed `version || kind || aead || revision || key_id || account_id || profile_id`; `account_id`/`profile_id` — storage namespace/аккаунт, передаваемые в decrypt; `revision` монотонен per `kind`, lower revision отклоняется; cross-account/cross-profile swap отклоняются.
- Ротация — state machine: `ClientStateKeyMeta` (MAC, tamper fail closed), counter/limit; ротация DEK переупаковывает DEK и перешифровывает только свой `kind`; ротация KEK переупаковывает DEK без перешифровки данных; atomic swap, crash recovery, N−1; спецификация — [`documents/security/client-state-envelope.md`](../security/client-state-envelope.md).
- Тесты: nonce uniqueness, rotation boundary/crash/two-tabs, rollback/replay rejection, cross-profile и cross-account envelope swap rejection, key-meta tamper, wrapped-DEK tamper.

### 10. CSP styles, layout invalidation и frame transaction

- **Committed web (Stage 1/2A):** Next.js CSP baseline; `style-src` nonce/hash для framework-injected styles, `'unsafe-inline'` запрещён; `data:` в `img-src` для user content запрещён; MIME allow-list — в SSR/renderer. **Media signed URL — bearer-capability:** `uid` — claim о владельце, не привязка к получателю; signing key — в KMS media-owning module (`flora-content`/`flora-messaging`); `flora-api` — internal route only, shell ключ не хранит; привязка к запросу — только shell-прокси/fetch+`Authorization`.
- **Stage 2B:** framework spike обязан доказать CSP/TT-совместимость до G1; `COEP: credentialless` для credentialless iframe (или `require-corp` + `CORP`); browser matrix.
- **Desktop:** frame transaction с retry bound; stale-map fallback запрещён; **`view_generation` растёт на layout-affecting изменениях (resize/font/locale/theme/DPI)**.

### 11. Документная дисциплина

- `next-architecture.md` — target-карта; Track B — `desktop-track.md`; Stage 2B — `stage2b-rust-ui.md`; волны/проверки/риски — `transition.md`; числа — только `budgets.md`/`estimates.md`/generated `metrics.md`; client state — `client-state-envelope.md`; media — `signed-urls.md`.
- Дубли оценок из §11 удаляются; §0 — срез, генерируемый `tools/metrics`, не гейт; LOC/import-числа — только `metrics.md`.
- `flora-client-api-contracts` + `flora-client-state` — split: generated API/SSR DTO отдельно от hand-authored envelope/key meta; shell/SSR не линкует secret-state. `flora-client-request` — request-building; `flora-client-fscp-state` — persistence `FscpState` в Stage 2A.
- **`ClientStateEnvelope.kind` — namespaced `StateKind`; доменные крейты владеют kind-константами; `flora-client-state` не знает FSCP/chat.**
- **`ClientStateKeyMeta` аутентифицирована MAC/AEAD; key-meta tamper — fail closed.**
- Имена-алиасы (`flora-client-core` → `flora-client`, `flora-ui-contracts` vs `flora-ui`, `view`/`session` → `canvas`/`text`) фиксируются в §1.1; `flora-ui-contracts` — Desktop-only (alias `flora-desktop-contracts`).
- Contract placement: `libs/*` — host-neutral; `products/*/crates/*-contracts` — wire/domain; `artifacts/contracts` — generated; `apps/_shared` — только host-адаптеры.
- Functional peer dependency: allowlist `flora-client-chat → fscp-client`, `flora-client-web(security/chat) → fscp-client`, адаптеры → kernels; без циклов, Social и apps.
- `Flora.Client` — functional product card в `architecture.md` §1.1/§2.0 (target note); `Desktop` — app product card (ADR-17).
- Media: user content — отдельный media origin + short-lived signed URL; **URL — bearer-capability; `uid` — claim о владельце, не привязка к получателю; signing key — в KMS media-owning module; `flora-api` — internal route only**; media-cookie не выпускается.
- `bff-contract` — один schema/state machine для Next.js Stage 1/2A и Rust shell Stage 2B; parity CI.
- `FscpInput { now, rng }`; purity CI запрещает ambient clock/RNG в `fscp-client`.
- **Stage 2A — один client-domain wasm-артефакт на route group; UI — TS transitional; Stage 2B — Rust UI committed, `wasm-entry` UI+domain.**
- **Security fixes:** key meta MAC, media bearer/TTL, refresh idempotency по `jti` + server `retry_nonce`, auth suite до W2b1, layout invalidation, per-route-group wasm decision.
- **Pre-execution closure:** [`ADR-20`](ADR-20-pre-execution-closure.md) (`accepted` 2026-11-12, W0a) — artifact per route group, Mobile IPC/handshake, a11y/IME/SEO gates, legacy state migration, WebView threat model, no-JS/SSR data-loading, capped remediation, execution premise, complexity budget.
- **Status:** accepted 2026-11-12 (W0a); target rev 20 scope; W0b блокирован до W0a entry checklist; accepted ADR-00/08 не редактируются, errata — в этом ADR. `ADR-18` accepted переводит Stage 2B в committed; `ADR-19` accepted → **superseded by ADR-22**; Mobile UI — native Kotlin/Swift + Rust core. `ADR-20` — pre-execution closure; `ADR-22` — platform UI substrates.

## Последствия

- Target-продукт — Stage 1 + Stage 2A + Stage 2B + Mobile; Stage 2B committed (ADR-18); Mobile committed (ADR-22: native Kotlin/Swift + Rust core; ADR-19 superseded); goal (a) — committed route list Stage 2B; Mobile UI — native, host-glue только платформенный. Next.js/React UI — transitional до W7c/W8; Expo/RN — до W9d.
- Track B-детали уходят из target; `next-architecture.md` сокращается, `desktop-track.md` — единственное место Track B-дизайна; Stage 2B-детали — `stage2b-rust-ui.md`.
- W0b добавляет `flora-client-api-contracts`/`flora-client-request`/`flora-client-state`/`flora-client-fscp-state`, `flora-client-web`, `bff-contract`, `flora-contracts-schema`; `libs/view-id`/`render-contracts`/`ui`/`wasm-entry` — Stage 2B; W0b обновляет §2.3 `architecture.md` и per-crate adjacency в валидаторе.
- W2d — **committed** (product decision 2026-11-12): goal (a) включает chat; W7c DoD обещает полный committed route list; residual отсутствует.
- Оценки: Stage 1, Stage 2A, Stage 2B, Mobile, Desktop — только [`estimates.md`](../plan/estimates.md); в ADR числа не дублируются. W2d — только при chat в скоупе. Full web + Mobile — 133–211 без W2d; с W2d — 143–227.
- `ADR-00/01/03/08/09/11/12/13/14/15/17/18/19` читаются вместе с этим ADR; при расхождении для target v20 побеждает ADR-16 rev 20 после `accepted`, до этого — accepted ADR-00/01/08/17/18/19.

## Rev 20.1 errata (review closure)

- **End-state:** W7c удаляет Next.js только для committed non-chat routes; chat residual без W2d; Gov — отдельное committed W8; `@flora/client-core` removal tracks last TS consumer. **[Историческая норма rev 20.1; product decision 2026-11-12: W7c удаляет Next.js для полного committed route list, включая chat; residual отсутствует — см. Rev 20.4 errata.]**
- **Auth edge:** Stage 1/2A Next.js front-door; Stage 2B Rust shell front-door, Next.js upstream с `UpstreamContext`/`/_internal/upstream/*`, без cookies/CSP/CSRF.
- **DEK keyring:** DEK per `kind`; `ClientStateKeyMeta` per kind; `writes`/limit/state per kind; KEK shared.
- **Entry contract:** production `wasm-entry` exports only facade; Mobile `flora-client-host` — отдельный entry contract.
- **Ownership:** `bff-contract` behavior/policy; `shell-contract` wire + SSE envelope + `UpstreamContext`.
- **FCS split:** Stage 2A/2B — FCS-1 only; ML-KEM/ML-DSA — feature `fcs2`, FCS-2 program.
- **UI budget:** route-group cap 2.0 MB; UI sub-budget W0a; full-route-group spike W6b/W7b1.
- **Security:** no-JS proactive refresh; bridge logout; `flora-api` separate endpoint mandatory; FSCP epoch check.

## Rev 20.2 errata (spec revision)

- **Goal/W2d:** chat входит в цель только при committed W2d; иначе W0a фиксирует permanent dual-stack residual (owner/review date); молчаливое исключение запрещено.
- **Media signing:** signing key/policy — один media-owning модуль (`flora-content` или `flora-messaging`, фиксируется W0a; второй потребляет через `*-contracts`) + KMS; `flora-api` — internal route only; public routes/DTO не меняются.
- **CSRF vs context:** stable `__Host-flora_csrf` отделён от 30-секундного `UpstreamContext`; anonymous Gov/public flow описан.
- **Native edge:** ingress allow-list — shell only; native — public Bearer + rate-limit; mTLS/app attestation обязательны, если нужен allow-list для native. **[Rev 21.3 errata: binding — DPoP (ES256), см. ниже.]**
- **Upstream keyring:** KMS-backed key ring, `kid`, multi-instance, rotation/revoke.
- **Client state:** `ClientStateKeyMeta.mac_key_id`; KEK rotation re-MAC всех kind.
- **FSCP epoch contract:** server DTO — `flora-messaging-contracts` (owner); generated copy — `flora-client-api-contracts`; server validation — `fscp-core` over primitives (`last_epoch`/`last_sequence`), `flora-messaging` maps DTO → primitives; epoch store — `flora-messaging`; маршрут: клиент → shell `/api/fscp/epoch-check` (auth/CSRF/rate-limit; bff/shell route table) → `flora-api` internal route (напрямую в браузер не публикуется).
- **Bridge schema:** SoT — `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift; Rust — generated-крейт `flora-client-bridge-contracts`; host/ffi — consumers; hand-written DTO запрещены.
- **Gov Tier 1:** W8 start gate; до этого Gov — announced, не committed-closed.
- **Hop budget:** две proxy-only топологии (callback Next.js→shell / shell-prefetch); прямой `Next.js → flora-api` запрещён; W0a выбирает одну и фиксирует числа.
- **FCS-2:** вне target stack/волн; target rev 20 — FCS-1.

**Rev 21.3 errata (2026-11-15):** native edge binding — **DPoP (RFC 9449), ES256, per-device non-exportable key**; plain Bearer rejected; «mTLS/app attestation» как binding заменены; app attestation — optional issuance-time check. Service identity shell → `flora-api` — **short-lived service JWT** (EdDSA, KMS `kid`, `aud=flora-api-internal`, TTL ≤5 min). Canonical — W0a record items 40–41; [`token-lifecycle.md`](../security/token-lifecycle.md).

## Rev 20.3 review closure (2026-11-12)

Независимое ревью закрыло контрактные швы без смены product scope:

- **Hop topology:** две proxy-only топологии — callback Next.js→shell / shell-prefetch; прямой `Next.js → flora-api` запрещён; `flora-api` не получает вторую auth-схему.
- **FSCP cutover:** `W2c1a` canary требует messaging origin и chat production consumer; `W2c1b` без них не закрывается; `W2c1a` включает минимальный `StateStore` + legacy import, `W2c2` — hardening/keyring/rotation; fallback-флаг — signed release/config, downgrade fail closed.
- **FSCP epoch:** server DTO — `flora-messaging-contracts`; generated copy — `flora-client-api-contracts`; `fscp-core` validates primitives, `flora-messaging` maps; shell proxy route входит в bff/shell route table.
- **Bridge schema:** Rust-типы — generated-крейт `flora-client-bridge-contracts`; host/ffi — consumers; `flora-client-host` не использует `flora-client-api-contracts` как форму bridge.
- **Stage 2B parity:** asset/image/font/sitemap pipeline — owner W7a; W7c/W8 — parity; SSR output encoding/XSS — G1/G2.
- **Stage 1 consumer:** `/feed`; `/login` — auth/BFF smoke.

## Пересмотр

Триггеры: W0a accept; Stage 2A cutover; G1/G2 (Stage 2B); named Desktop-продукт; изменение Stage 2A > 30%; security-инцидент envelope/CSP/media; cross-route budget не сходится; отказ от one-language UI. Пересмотр — W0a и после G2.

## Rev 20.4 errata (product decision 2026-11-12)

Продуктовые решения закрывают W0a-развилки; scope ratify в W0a без пересмотра:

- **Stage 2A — full committed:** `W1a+W1b+W2c1` + `W2a2+W2b2+W2c2`; retention review и сворачивание в per-route Stage 2B не применяются.
- **W2d/chat — committed:** FSCP cutover имеет production consumer; Web `/messages` — Rust UI W7b2a; Mobile chat — Rust UI W9c2; `products/FSCP/ts` removed at W2c1b; `@flora/client-core`/`packages/flora-design` at W9e; residual отсутствует.
- **Media signing — per media-owning module:** `flora-content` — general media; `flora-messaging` — chat attachments; каждый владеет KMS key/`kid` ring/access check; shared `media-signing-contracts`; no cross-module delegation; media origin — combined public ring by `kid`.
- **Hop topology — callback Next.js → shell selected;** shell-prefetch не выбран; прямой `Next.js → flora-api` запрещён.
- **Framework — Leptos product preference;** Dioxus — только hard fail 2+ gates + explicit user decision.
- **Mobile host — Tauri 2 Mobile primary, custom host fallback;** один bridge contract + shared host-side dispatch; W0a spike по secure origin/wasm delivery/IPC/push-camera-audio-background/packaging; loser removed; dual host в production запрещён.
- **Legacy migration:** `documents/security/legacy-state-migration.md`; `fscp.profile`/`fscp.session`/`fscp.keyBackup`; W2c1a hard gate.
- **Baseline/Tier 1:** `documents/perf/baseline-capture.md`; Web Tier 1 approved product owner 2026-11-12; architect/security sign-off — W0a; Gov Tier 1 — W8 start gate.
- Оценки — [`estimates.md`](../plan/estimates.md); детали — [`next-architecture.md`](../../next-architecture.md) §0.6, [`w0a-decision-record.md`](../plan/w0a-decision-record.md).

## Rev 20.5 execution errata (2026-11-12, variant B)

- **`W2c1` split:** `W2c1a` — Stage 2A SoT cutover + TS fallback; `W2c1b` — Stage 2B after `W7b2a2` (30-day canary + TS removal).
- **Stage 2A closure** = `W1a+W1b+W2c1a` + `W2a2+W2b2+W2c2`; `W2c1b` — Stage 2B cleanup.
- **`W7c` depends on `W2c1b`;** `W2c1b` precedes the `W7c` TS=0 gate.
- **W2d — domain-only:** `W2d` delivers domain mirrors (`flora-client-chat`, economy/personhood/frc-i) and does not expose a production chat surface; production Web `/messages` + messaging origin — `W7b2a2`. Wording «production consumer» in Rev 20.4 is read as domain consumer; product scope не меняется.
- **`W2c1a` production write gate:** production envelope write/legacy wipe — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; до этого — shadow/parity.
- Product scope не меняется; меняются границы волн и оценки; estimates re-scope pending.
