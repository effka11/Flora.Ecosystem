# Архитектурная карта Flora.Ecosystem

> Единая карта системы «с высоты птичьего полёта»: назначение, продуктовая топология, границы модулей, сквозные потоки данных, нормативные инварианты и технический долг. Документ описывает **взаимосвязи**, а не внутренности методов. Нормативные спецификации — в [`documents/`](documents/), правила границ — в [`agents.md`](agents.md) и [`.agents/skills/`](.agents/skills/).
>
> **История.** Ранее здесь был as-is-снимок C#-эпохи, а [`next_architecture.md`](next_architecture.md) — планом миграции C#→Rust. Миграция завершена 2026-07-15 (Фаза 5), оба документа сведены в этот файл: §§1–4 и §§7–12 описывают действующую Rust-систему и её инварианты, §§5–6 сохраняют историю strangler-миграции. **Будущая архитектура** (полный уход от TypeScript, клиентский Rust-стек, движки композиции) описана в новом [`next_architecture.md`](next_architecture.md).

---

## 1. Обзор системы (High-Level Overview)

Flora.Ecosystem — модульная некоммерческая цифровая экосистема. Архитектурно это **модульный монолит** на хосте плюс набор **равноправных продуктов** под [`products/`](products/).

**As-is:** единый процесс-хост Rust [`flora-api`](backend/crates/flora_api) разворачивает доменные модули Social ([`products/flora_social/crates/modules/*`](products/flora_social/crates/modules)). Модули общаются через `*-contracts`. Functional-пиры в `products/{FIRA,FSA,FSCP,FRC,FEP,FGP,FPP,fgce}` — отдельные крейты.

Стек: **Rust** на бэкенде (axum + sqlx + tokio), **Next.js 16 / TypeScript** и **Expo / React Native** на клиентах, PostgreSQL (схема `flora_core`). Клиенты разделяют [`@flora/client-core`](packages/flora_client_core); functional-клиентский код (FSCP, FRC-I, FEP) имеет SoT в соответствующем `products/<Name>/`. Целевой уход от TypeScript — [`next_architecture.md`](next_architecture.md).

### 1.1. Продуктовая топология (пиры)

Все конечные продукты экосистемы — **пиры** под `products/` (не «всё внутри Social»). Два класса с разной формой поставки:

| Класс | Примеры | Суть |
| --- | --- | --- |
| **App** (`PRODUCT_CLASS: app`) | Flora.Social; зарезервированы: Flora.Browser, Flora.Email, Flora.OS | Конечное приложение: composition, HTTP, свои доменные модули; опционально `client/` для shells |
| **Functional** (`PRODUCT_CLASS: functional`) | FIRA, FSA, FSCP, FRC, FGP, FEP, FPP, FGCE Trellis | Headless / **embeddable**: без своего Apps-shell; встраиваемая функция (алгоритм, поиск, крипто, кодек, экономика, governance, personhood, композиция 2D). FGCE Trellis — продукт [`products/fgce`](products/fgce) с собственным standalone workspace; нормативная спека — [`products/fgce/docs/fgce.md`](products/fgce/docs/fgce.md), карточка — [`documents/fgce/fgce.md`](documents/fgce/fgce.md) |

Functional **не зависят** от Social; Social (и другие App) зависят от их kernel/contracts (и опционально `*-runtime`). «Вставить в чужой проект» = зависимость на **kernel** (+ contracts). `*-runtime` — Flora-host adapter (sqlx/axum + `flora-shared`); владеет только своими таблицами.

**Target note (next-architecture rev 21.2, 2026-11-14).** `Flora.Client` — functional-продукт: `flora-client-api-contracts` (generated API/SSR DTO) + `flora-client-bridge-contracts` (generated bridge DTO) + `flora-client-request` (request-building) + `flora-client-state` (envelope/key meta) + `flora-client-fscp-state` (persistence `FscpState`), `flora-client`, `flora-client-web` — wasm-bindgen-библиотека для web (`core`/`fscp`/`chat`), `flora-client-http` — Stage 2B Rust shell/SSR, `flora-client-native`, `flora-client-ffi` — Mobile UI path + background, `flora-client-chat`. `flora-client-host` удалён. Functional peer dependency допускается только по allowlist (`flora-client-fscp-state → fscp-client`, `flora-client-chat → fscp-client`, `flora-client-web(security/chat) → fscp-client`, адаптеры → kernels), без циклов, Social и apps. `libs/*` — host-neutral contracts/библиотеки (`view-id`, `render-contracts`, `flora_trellis`); `libs/ui-contracts`/`fgui`/`fgm`/`fgfx`/`fgt`/`a11y` — future Desktop, не создаются; `apps/_shared` — только host-адаптеры/UI/drivers; логический split — web-only `server`/`ui` (`apps/_shared/web` и `apps/_shared/desktop` не создаются; Desktop — reserved). **Target rev 21.2:** Stage 1 — contracts + BFF + один TS consumer (`W2a1s+W2a1+W2b1`); **Stage 2A — Rust-домен за переходным Next.js UI** (`W1a+W1b+W2c1a+W2a2+W2b2+W2c2`) — committed full; `W2c1b-security` — non-chat cleanup after fallback window (not gated on `W7b2a2`); `W2c1b-chat` — after `W7b2a2` canary; **Stage 2B — Leptos web UI + `flora-client-http` — committed (ADR-18)**; TS/React UI удаляется per-route до W7c/W8; W2d — domain-only, production web chat — W7b2a2; Tier 2 non-chat — committed 2026-12-12 (в 0-TS DoD); Tier 3 — вне DoD; `products/fscp/ts` — `W2c1b-security`; `@flora/client-core`/`packages/flora_design` — W9e. **Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core — committed (ADR-22); ADR-19 superseded; one FFI/bridge contract; no WebView/Tauri; W9a–W9e; chat — W9c2.** **Desktop shell — not developed/reserved (ADR-17 deferred); `apps/social_desktop`/`apps/gov_desktop` — reserved README-only; Desktop-крейты/волны не создаются; FGCE engine/bindings существуют.** `flora-ui-contracts` — future Desktop-only. Pre-execution closure — [`ADR-20`](documents/adr/adr_20_pre_execution_closure.md) (`accepted` 2026-11-12, W0a): artifact per route group, Mobile IPC/handshake (rev 21: FFI/bridge), a11y/IME/SEO gates, legacy state migration, native mobile security, no-JS/SSR data-loading, capped remediation, execution premise, Tier 1 route list. **Review closure:** end-state chat/Gov, auth-edge topology (`UpstreamContext` read-only, form-scoped `RenderContext`, callback hop), token lifecycle (web token-free, native secure store), FFI critical/droppable + snapshot/resync, backup RPO, DEK keyring, bff/shell ownership, FCS-1/FCS-2 split, media signing per media-owning module + `media-signing-contracts`, legacy mapping, `profile_id` per origin, key-meta account binding, `state_kinds` registry, W2c1a shadow semantics, residual topology, native media sign — [`next_architecture.md`](next_architecture.md) §0.5/§0.6/§0.7/§0.8.

**apps/** остаются в корне (target shells: `social-web`, `gov-web`, `social-mobile`, `www`; reserved: `social-desktop`, `gov-desktop`). **Desktop — not developed/reserved (ADR-22); `apps/social_desktop`/`apps/gov_desktop` — reserved README-only; detail — `documents/plan/desktop_track.md` (future reference).** Запрещено `products/*` → `apps/*`. Три слоя клиента: shell → optional App `client/` → functional TS/wasm SoT в продукте; `@flora/client-core` — транспорт + реэкспорт.

Нормативные спеки — только в [`documents/`](documents/). Пустые каталоги будущих App не создавать.

```mermaid
flowchart TB
  subgraph appProducts [App products]
    Social["Flora.Social"]
  end
  subgraph functionalProducts [Functional products]
    FIRA["FIRA"]
    FSA["FSA"]
    FSCP["FSCP"]
    FRC["FRC"]
    FGP["FGP"]
    FEP["FEP"]
    FPP["FPP"]
    FGCE["FGCE Trellis"]
  end
  Social --> FIRA
  Social --> FSA
  Social --> FSCP
  Social --> FRC
  Social --> FGP
  Social --> FEP
  Social --> FPP
  Social --> FGCE
  FSA -. "AffinitySnapshot (данные, не код)" .-> FIRA
```

### 1.2. Рамки и заморозки

Действуют до отдельного архитектурного решения; нарушение — не «улучшение», а смена контракта.

- **Публичный HTTP-контракт заморожен:** пути, формы JSON, статус-коды, заголовки. Исключения оформляются явно (например, вывод legacy-маршрутов после консолидации клиента).
- **Данные:** одна БД и схема `flora_core`; каждый модуль владеет своими таблицами и меняет их только сам. Прямое чтение/запись чужой БД запрещены.
- **FSCP wire:** v1 retired by [`ADR-26`](documents/adr/adr_26_fcs2_only_cutover.md); v1 write/read удаляются атомарно на `FCS2-G2`. **Crypto suite:** `FCS-2` — единственный suite; нормативная спека — [`fscp_v2.md`](documents/security/fscp_v2.md) ([`ADR-21`](documents/adr/adr_21_crypto_suite_pq_migration.md)); v1 historical archive — [`fscp_v1_historical.md`](documents/security/fscp_v1_historical.md).
- **Формулы** (FIRA и пр.) не меняются без golden-векторов; [`documents/test-vectors/**`](documents/test-vectors) и [`artifacts/contract-fixtures/**`](artifacts/contract-fixtures) руками не редактируются — только регенерация из эталонной реализации.
- **Публичные порты** живут только в `*-contracts`; внутренние типы модуля наружу не экспортируются.

---

## 2. Продукты и Rust workspace

### 2.0. Продуктовая топология

Пиры под [`products/`](products/). Классы и правила — §1.1. Ключевое:

- **App:** Flora.Social — доменные модули Auth/Users/Content/Messaging/Chat Organizer/Music/Notifications/Verification являются **внутренностями** Social, а не пирами.
- **Functional:** FIRA, FSA, FSCP, FRC, FGP, FEP, FPP, FGCE — kernel/contracts (+ опц. runtime); не зависят от Social.
- **UIP** — DTO в `fira-contracts`; Users владеет персистенцией и маппит в `InterestProfile`.
- **FSA** — kernel+contracts (анализ/индекс/BM25F/персонализация); мост FIRA→FSA — данные (`AffinitySnapshot`), не код.
- **FPP** — kernel+contracts; таблицы `personhood_*` пишет только Verification (Social).
- **FSCP scope:** wire + crypto + серверный валидатор + клиентский session FSM. Epochs/backup/devices — Messaging / [`documents/security/e2e_security.md`](documents/security/e2e_security.md). **Клиентский SoT сегодня — TypeScript** (`products/fscp/ts`); Rust-клиента сессии пока нет. **Crypto suite:** `FCS-2` — единственный suite (`P-FCS2`, [`ADR-21`](documents/adr/adr_21_crypto_suite_pq_migration.md) + [`ADR-26`](documents/adr/adr_26_fcs2_only_cutover.md)); v1 retired.
- **Flora.Client (target, rev 21)** — functional product: `flora-client-api-contracts` + `flora-client-bridge-contracts` + `flora-client-request` + `flora-client-state` + `flora-client-fscp-state`, `flora-client` (core), `flora-client-web` (wasm-bindgen-библиотека; профили `core`/`fscp`/`chat`), `flora-client-http` (Stage 2B Rust shell/SSR), `flora-client-native`, `flora-client-ffi` (Mobile UI path + background), `flora-client-chat`; core → api-contracts + request; request → api-contracts; state → external; fscp-state → state + `fscp-client`; chat → core + fscp + state + fscp-state; native → core + fscp (facade для FFI) + kernels; ffi → native + chat + fscp-state + bridge DTO; kernels — только адаптеры; без Social/apps. **Stage 2A — Rust-домен за переходным Next.js UI; Stage 2B — Leptos web UI + `flora-client-http` committed (ADR-18); Mobile — native UI + Rust core committed (ADR-22); `flora-client-host` удалён.**
- **Desktop (reserved, ADR-22)** — not developed: reserved shells `apps/social_desktop` + `apps/gov_desktop` (README-only); Track B (`libs/ui-contracts`, `fgui`, `fgm`, `fgfx`, `fgt`, `a11y`, `ui-driver`, `fgce-adapter`, `text-adapter`, `canvas-ui`) не создаётся; web-target Track B не содержит; future ADR after W7c/W9e.
- **FGCE scope:** растр + композиция + дерево боксов; текста, ввода, анимации и эффектов в ядре нет ([`products/fgce/docs/fgce.md`](products/fgce/docs/fgce.md)).
- **Один Cargo workspace** — корень [`Cargo.toml`](Cargo.toml). FGCE — исключение: собственный standalone workspace с контрактом копирования крейта.
- Functional → Social = **запрещено** (валидатор).

**Shell vs product.** `apps/*` — оболочки доставки (origin, auth edge, SSR, cookies, CSP, deploy). `products/*` — доменные продукты. `apps/social_web` — Social web shell; домен — `products/flora_social` (current `products/flora_social`). `apps/gov_web` — Gov web shell; Gov-специфичная доменная логика, если появится, идёт в `products/gov`, а не в shell. `apps/mobile` — Social mobile shell (current `apps/mobile`); Rust core — `products/flora_client` (current `products/flora_client`). `apps/www` — static apex. `apps/social_desktop`/`apps/gov_desktop` — reserved README-only (target `apps/social_desktop`/`apps/gov_desktop`). **Имена путей — `snake_case` (ADR-25, 2026-11-22): целевые каталоги — `apps/web`, `apps/gov`, `apps/mobile`, `apps/www`, `apps/social_web`, `apps/gov_web`, `products/flora_social`, `products/flora_client`, `products/fscp`; отображаемые имена (`Web`, `Gov`, `Flora.Social`, `FSCP`) не меняются. Текущие PascalCase/kebab пути — legacy до `W6c`/`P6-0`.**

| Shell | Target path | Домен / канал | Замечание |
| --- | --- | --- | --- |
| social-web | `apps/social_web` | Social / web | текущий `apps/social_web` (legacy `apps/web` удаляется на `W7c`); Social domain — `products/flora_social` |
| gov-web | `apps/gov_web` | Gov / web | текущий `apps/gov_web` (legacy `apps/gov` удаляется на `W8`); gov-specific domain logic — `products/gov` при появлении |
| mobile | `apps/mobile` | Social / mobile | текущий `apps/mobile` (Expo/RN, `W9d`); Rust core — `products/flora_client` |
| www | `apps/www` | apex / static | host-based exception |
| social-desktop | `apps/social_desktop` | Social / desktop | reserved README-only; no code until future ADR |
| gov-desktop | `apps/gov_desktop` | Gov / desktop | reserved README-only; no code until future ADR |

### 2.1. Расположение и структура

Единый Cargo workspace — **корень репозитория** [`Cargo.toml`](Cargo.toml). Каталог `backend/` хранит host-крейты, конфиг и паритет-харнесс.

```
Cargo.toml                      # workspace members → backend/crates + products/*/crates
products/
  flora_social/                 # PRODUCT_CLASS: app — composition + modules/*
  fira/ FSA/ fscp/ FRC/ FEP/ FGP/ FPP/
  fgce/                         # PRODUCT_CLASS: functional — standalone workspace (§1, «Поставка»)
backend/
  crates/ flora-api, flora-shared, flora-migrate, infrastructure/flora_grpc_bridge
  tests/parity/
  appsettings.json
apps/  packages/  documents/  infrastructure/
libs/                           # target rev 21.2: host-neutral; Stage 2B web (view-id, render-contracts, flora_trellis — client trellis ADR-28); ui-contracts/fgui/fgm/fgfx/fgt/a11y — future Desktop, не создаются; Web — Leptos; Mobile — native UI + Rust core (ADR-22); Next.js — transitional, read-only upstream
```

Дерево выше — **as-is до `W6c`/`P6-0`**. Целевые пути — `snake_case` (ADR-25): `products/flora_social`, `products/flora_client`, `products/{fira,fsa,fscp,frc,fep,fgp,fpp}`, `backend/crates/{flora_api,flora_shared,flora_migrate,infrastructure/flora_grpc_bridge}`, `backend/tests/parity`, `apps/{web,gov,mobile,www,social_web,gov_web}`, `packages/{flora_client_core,flora_design}`, `libs/{flora_tokens,flora_trellis,render_contracts,service_auth,view_id}`. Отображаемые имена продуктов и идентификаторы (crate/package names, HTTP routes, wire IDs) не меняются.

### 2.2. Гранулярность крейтов

- **App Social:** два крейта на доменный модуль (`flora-<module>` + `flora-<module>-contracts`); слоистость внутри крейта (`domain/application/infrastructure/http` + `compose()`).
- **Functional:** `*-contracts` + `*-core`/`*-crypto` (portable, wasm32 где нужно) + опц. `*-runtime` (Flora-host). FRC: `frc-a-core`, `frc-i`, `frc-v`, CLI tools — members того же workspace.
- **FGCE:** один публичный крейт `fgce` (без зависимостей и `unsafe`), адаптер `fgce-wasm` с C ABI — отдельный крейт, в поставку ядра не входит.
- **Client trellis:** `libs/flora_trellis` — чистый валидатор/резолвер размещения (ADR-28), без зависимостей и `unsafe`, wasm32 + native; consumer — генератор `flora_tokens` и conformance, не runtime UI.
- Модуль/runtime экспортирует `compose` / `router` / `spawn_workers` по мере готовности HTTP.

### 2.3. Правила зависимостей (порт Validate-Architecture)

| Crate | Может зависеть от |
| --- | --- |
| `flora-api` | `flora-social`, `flora-shared` |
| `flora-social` | корни модулей Social, functional `*-runtime`/`*-core` по необходимости, `flora-shared` |
| `flora-<module>` (Social) | свой/чужие `*-contracts`, functional contracts/core, свой crypto, `flora-shared` |
| `*-contracts` | `flora-shared` (Social) или только внешние (functional, предпочтительно) |
| functional `*-crypto` / FRC cores / `fscp-core` / `fira-core` / `fsa-core` | только внешние crates (+ другие crates того же functional-продукта) |
| `functional *-runtime` | свой crypto/contracts, `flora-shared`, другие **functional**-contracts |
| `flora-client-api-contracts` | только внешние (generated API/SSR DTO) |
| `flora-client-bridge-contracts` | только внешние (generated bridge DTO; без логики) |
| `flora-client-request` | `flora-client-api-contracts`; без I/O |
| `flora-client-state` | только внешние (envelope/key meta) |
| `flora-client-fscp-state` | `flora-client-state`, `fscp-client` |
| `flora-client` (core) | `flora-client-api-contracts`, `flora-client-request`, `flora-client-state`; без fscp/kernels |
| `flora-client-chat` | `flora-client`, `fscp-client`, `flora-client-state`, `flora-client-fscp-state` |
| `flora-client-web` | core/request/state/fscp/fscp-state; `flora-client-chat` — feature `chat`; kernels — только адаптеры |
| `flora-client-http` | `flora-client-request`, `flora-client-api-contracts`; Stage 2B |
| `flora-client-ffi` | `flora-client-native`, `flora-client-fscp-state`, `flora-client-bridge-contracts` (bridge command/event DTO); FFI envelope — owner `flora-client-ffi`; `flora-client-chat` — feature `chat` (W2d); **Mobile UI path** |
| `flora-client-host` (removed) | — |
| `flora-client-native` | `flora-client`, `flora-client-fscp` (facade composition для FFI; P7-1a), `flora-economy-crypto`, `fpp-core`, `frc-i` (только адаптеры kernels) |
| `libs/*` | только внешние + `libs/view_id`/`libs/ui-contracts`; **исключение:** `libs/flora_tokens → libs/flora_trellis` (build/CI-валидация layout, ADR-28); не apps/products/Social |
| `apps/_shared/*` | `libs/*`, functional kernels/adapters; не apps |
| `fgce` (ядро) | **ничего**: `[dependencies]` пуст, `unsafe_code = "forbid"` |
| `flora-shared` | только внешние crates |
| Любой Functional | **не** `flora-social` и не `modules/flora-*` Social |

Проверка — [`tools/validate_architecture_rust.ps1`](tools/validate_architecture_rust.ps1) + CI (`fmt`, `clippy -D warnings`, `cargo deny`).

### 2.4. Композиция вместо DI-контейнера

`flora-social` собирает модули Social и подключает functional engines (FIRA, FSCP validator, FEP/FGP runtime, FRC через infrastructure). Порядок слияния роутеров: `Users → Verification → Auth → Notifications → Content → Messaging → Chat Organizer → Music` (+ Economy по флагу). Точка входа — [`compose_product`](products/flora_social/crates/flora_social/src/lib.rs); результат — `ProductComposition { router, background }`.

### 2.5. Карта компонентов (as-is)

```mermaid
flowchart TD
    subgraph clients [apps — клиенты]
        Web["apps/web — Next.js 16"]
        Gov["apps/gov — Next.js 16"]
        Mobile["apps/mobile — Expo RN"]
        Www["apps/www — static"]
    end
    subgraph pkg [packages]
        Core["@flora/client-core — TS SDK"]
        Design["@flora/design"]
    end
    subgraph host [backend/crates]
        Api["flora-api — хост, middleware, gateway"]
        Shared["flora-shared — утилиты"]
        Migrate["flora-migrate — sqlx migrate"]
        Bridge["flora-grpc-bridge — переходный"]
    end
    subgraph product [products/flora_social]
        Social["flora-social — композиция"]
    end
    subgraph modules [modules — бизнес-логика]
        Auth["flora-auth"]
        Users["flora-users"]
        Content["flora-content"]
        Messaging["flora-messaging"]
        Organizer["flora-chat-organizer"]
        Music["flora-music"]
        Notif["flora-notifications"]
        Verify["flora-verification"]
    end
    Db[("PostgreSQL — flora_core")]

    Web --> Core
    Gov --> Core
    Mobile --> Core
    Web -->|"REST / SSE"| Api
    Gov -->|"REST"| Api
    Mobile -->|"REST / SSE"| Api
    Api --> Social
    Social --> Users
    Social --> Verify
    Social --> Auth
    Social --> Notif
    Social --> Content
    Social --> Messaging
    Social --> Organizer
    Social --> Music
    Auth --> Db
    Users --> Db
    Content --> Db
    Messaging --> Db
    Organizer --> Db
    Music --> Db
    Notif --> Db
    Verify --> Db
    Migrate -.->|"миграции"| Db
```

| Компонент | Зона ответственности | Точки входа |
| --- | --- | --- |
| **flora-api** | Хостинг: конфиг, tracing, CORS, проверка версии клиента, client IP, access log, нативные `/`, `/health`, `/version`, gateway-fallback. **Без бизнес-логики.** | [`src/lib.rs`](backend/crates/flora_api/src/lib.rs), [`routes.rs`](backend/crates/flora_api/src/routes.rs), [`client_version.rs`](backend/crates/flora_api/src/client_version.rs), [`proxy.rs`](backend/crates/flora_api/src/proxy.rs) |
| **flora-social** | Composition root продукта: сборка роутеров модулей, JWT-слой, фоновые задачи (Music workers, Verification gRPC). Без бизнес-логики. | [`src/lib.rs`](products/flora_social/crates/flora_social/src/lib.rs), [`jwt_layer.rs`](products/flora_social/crates/flora_social/src/jwt_layer.rs) |
| **flora-auth** | Аккаунты, Argon2id, JWT/refresh-сессии, 2FA/TOTP, регистрация по email (через Verification), смена email/телефона, журнал безопасности, rate limit | [`src/lib.rs`](products/flora_social/crates/modules/flora_auth/src/lib.rs), [`http/mod.rs`](products/flora_social/crates/modules/flora_auth/src/http/mod.rs) |
| **flora-users** | Профили, аватары, граф подписок, приватность, блокировки, presence, FIRA-P | [`src/lib.rs`](products/flora_social/crates/modules/flora_users/src/lib.rs) |
| **flora-content** | Посты, черновики, комментарии/лайки/репосты/просмотры, сообщества, FIRA-F/C, транскод видео (ffmpeg) | [`src/lib.rs`](products/flora_social/crates/modules/flora_content/src/lib.rs) |
| **flora-messaging** | DM (шифртекст FSCP), пагинация диалогов, voice/image/video-ассеты, E2E-инфраструктура (epochs, key/recovery backup, устройства, unlock-challenge), идемпотентность; структурная валидация конверта — через `fscp-core` | [`src/lib.rs`](products/flora_social/crates/modules/flora_messaging/src/lib.rs), [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs) |
| **flora-chat-organizer** | Opaque FSCP-ORG blob store: папки/архив/mute без чтения plaintext | [`src/lib.rs`](products/flora_social/crates/modules/flora_chat_organizer/src/lib.rs) |
| **flora-music** | Треки, плейлисты, избранное, артисты, транскод аудио, FIRA-M, жанры, фоновые workers | [`src/lib.rs`](products/flora_social/crates/modules/flora_music/src/lib.rs) |
| **flora-notifications** | In-app inbox, FCM/APNs push, SSE-хаб, диспетчер push, display-name для push | [`src/lib.rs`](products/flora_social/crates/modules/flora_notifications/src/lib.rs), [`src/http/mod.rs`](products/flora_social/crates/modules/flora_notifications/src/http/mod.rs) |
| **flora-verification** | Одноразовые email-challenge: код, SHA-256-хеш, SMTP, TTL 15 мин, validate/cancel, опциональный tonic-сервер | [`src/lib.rs`](products/flora_social/crates/modules/flora_verification/src/lib.rs) |
| **flora-shared** | Низкоуровневые утилиты: UUID v5/v7, latin-identifiers, конфиг ASP.NET-семантики, npgsql-строка. Без бизнес-логики. | [`backend/crates/flora_shared`](backend/crates/flora_shared) |
| **flora-migrate** | Применение миграций: sqlx migrate, отдельная таблица истории на модуль | [`src/registry.rs`](backend/crates/flora_migrate/src/registry.rs) |
| **flora-grpc-bridge** | Переходный межъязыковой мост (история, §5.2); protos сохранены в [`infrastructure/flora_grpc/protos/`](infrastructure/flora_grpc/protos) | [`src/lib.rs`](backend/crates/infrastructure/flora_grpc_bridge/src/lib.rs) |

### 2.6. Клиентский слой

| Компонент | Роль | Ключевые точки входа | Связанность |
| --- | --- | --- | --- |
| **packages/flora_client_core** | Общий «мозг» клиента: REST-транспорт, сессии/JWT, контракты, FSCP (реэкспорт SoT), экономика LIV, realtime-сигналы, телеметрия, UI-хелперы | Экспорты `./api`, `./auth`, `./fscp`, `./contracts`, `./signals`, `./storage`, `./telemetry`, `./crypto`, `./economy`, `./display`; [`src/api/client.ts`](packages/flora_client_core/src/api/client.ts) | Платформенно-независим; хранилища/sodium внедряются приложениями |
| **apps/web** | Толстый клиент Next.js App Router: `login` + `(dashboard)`: feed, messages, people, communities, music, notifications, profile, settings | Прокси [`app/api/*/route.ts`](apps/web/app), [`lib/social_api.ts`](apps/web/lib/social_api.ts), [`lib/auth.ts`](apps/web/lib/auth.ts), [`lib/fscp/`](apps/web/lib/fscp) | Использует client-core выборочно; держит **параллельный** REST/FSCP-слой (§9). Состояние: React Context + TTL-кэши |
| **apps/www** | Шелл apex `flora-s.net`: статика (`/`, `/health`), без Next и без Social/Gov | [`apps/www/public/`](apps/www/public) | Не импортирует Web/Gov; не ходит в API |
| **apps/gov** | Гражданский портал `gov.flora-s.net`, отдельный origin (порт 3001) | Same-origin прокси [`lib/flora_api_proxy.ts`](apps/gov/lib/flora_api_proxy.ts); [`app/_shell/gov_shell.tsx`](apps/gov/app/_shell/gov_shell.tsx) | Потребляет `@flora/client-core`; не импортирует `apps/web` |
| **apps/mobile** | Expo SDK 56 / RN, expo-router: `(auth)` и `(tabs)`; **target — native Kotlin/Compose + Swift/SwiftUI + Rust core (ADR-22)** | [`lib/api.ts`](apps/mobile/lib/api.ts), [`lib/session.ts`](apps/mobile/lib/session.ts), zustand + react-query | Консолидирован на `@flora/client-core`; нативные адаптеры: secure-store, MMKV, libsodium, quick-crypto; target — native Rust core + `flora-client-ffi`; WebView/Tauri UI отсутствуют |
| **apps/social_desktop**, **apps/gov_desktop** | **Не разрабатываются (ADR-22); reserved; future ADR after W7c/W9e** | `documents/plan/desktop_track.md` (future reference) | Desktop-крейты/волны не создаются; reserved README-only; web-target Track B не содержит |

### 2.7. Граф связанности модулей (только Contracts)

```mermaid
flowchart LR
    Auth["flora-auth"]
    Users["flora-users"]
    Content["flora-content"]
    Messaging["flora-messaging"]
    Notif["flora-notifications"]
    Verify["flora-verification"]
    Music["flora-music — изолирован"]

    Auth -->|"UserProfileProvisioner, UserProfileQueries, AccountDirectory"| Users
    Auth -->|"VerificationChallengePort"| Verify
    Content -->|"FollowGraphReader, AccountSanctionStatus"| Users
    Notif -->|"MessageSentNotifier, MessageTypingNotifier, MessageReadNotifier"| Messaging
    Notif -->|"UserProfileReadQueries, AccountDirectory"| Users
```

Связанность **низкая и однонаправленная**. Внутри модулей нет ссылок на чужой `domain`/`infrastructure` — связи идут через `*-contracts`. Инверсии портов: `MessageSentNotifier`/`MessageTypingNotifier` (Messaging → Notifications), `CommunityFollowStats` (Users → Content), `PasswordResetHook` (Auth → Messaging). `flora-music` и `flora-verification` не имеют исходящих межмодульных зависимостей.

### 2.8. Именование путей

**Правило (ADR-25, 2026-11-22): все пути внутри репозитория — `snake_case`.** Это касается и каталогов продуктов/проектов: `products/flora_social`, `products/fscp`, `apps/web`, `apps/gov`, `apps/mobile`, `apps/www`, `apps/social_web`, `infrastructure/flora_grpc`. Отображаемые имена (`Flora.Social`, `FSCP`, `Flora.Client`) и идентификаторы (HTTP-маршруты, wire/contract IDs, package/crate names, env/DB/i18n/CSS) не переименовываются: правило регулирует пути, не идентификаторы.

| Категория | Правило | Пример |
| --- | --- | --- |
| Исходники/каталоги | `snake_case` | `apps/social_web/view/src/leptos_view.rs` |
| Продукты/проекты | `snake_case` для каталога | `products/flora_social`, `apps/web` |
| Документация | lowercase, включая `readme`/`agents`/`claude` | `readme.md`, `agents.md`, `claude.md` |
| Обязательный формат | имя диктует tool/framework | `Cargo.toml`, `package.json`, `layout.tsx`, `AndroidManifest.xml` |
| Generated/frozen | не переименовывать | `target/`, `artifacts/`, `documents/test-vectors`, `contract-fixtures` |
| Идентификаторы | не пути | `/feed`, `@flora/client-core`, `flora-social`, `flora-auth` |
| Публичный адрес | заморожен | опубликованный URL/static asset/wire ID |
| Корень репозитория | вне правила (переименовывает пользователь) | `Flora.Ecosystem` |

- Новые пути — `snake_case` с 2026-11-22 (review + [`agents.md`](agents.md)); существующее дерево нормализуется волной `W6c` / `P6-0` до `P6-1`, не в текущих срезах.
- Проверка — `tools/check_path_names.mjs` + allowlist/baseline (`baseline` пуст; гейт `check:paths` в `npm run ci`).
- Конфликт «путь = замороженный публичный адрес» решается в пользу контракта; путь ретируется или получает redirect/contract update.
- Детали и исключения — [`ADR-25`](documents/adr/adr_25_naming_snake_case.md).

---

## 3. Потоки данных (Data Flow)

### 3.1. Аутентифицированный HTTP-запрос (UI → БД)

```mermaid
sequenceDiagram
    participant U as Браузер (apps/web)
    participant N as Next route handler (app/api/*)
    participant A as flora-api (middleware)
    participant C as flora-social (router)
    participant M as модуль (application)
    participant DB as PostgreSQL

    U->>N: fetch /api/... (Bearer JWT)
    N->>A: проксирование на FLORA_API_UPSTREAM
    A->>A: версия клиента, JWT, rate limit, CORS
    A->>C: маршрутизация
    C->>M: вызов сервиса модуля (Contracts)
    M->>DB: sqlx-запрос (свои таблицы)
    DB-->>M: строки
    M-->>C: DTO
    C-->>A: JSON (camelCase)
    A-->>N: HTTP-ответ
    N-->>U: JSON
```

Веб по умолчанию ходит на собственный origin (`/api/*`), Next проксирует на `flora-api` (`FLORA_API_UPSTREAM`); мобильный обращается к API напрямую. При истечении access-токена клиент выполняет single-flight `refresh`.

### 3.2. FSCP — отправка и чтение E2E-сообщения

```mermaid
sequenceDiagram
    participant S as Отправитель (client-core/fscp)
    participant API as flora-api / flora-messaging
    participant R as Получатель (client-core/fscp)

    Note over S,R: Bootstrap — один раз на устройство
    S->>API: PUT /api/auth/me/e2e-public-key (X25519 pub)
    API-->>S: deviceUuid (+ опц. парольный backup, Argon2id)

    Note over S: Отправка
    S->>API: GET e2e-public-key получателя
    API-->>S: X25519 pub получателя
    S->>S: messageKey 32B; тело XChaCha20-Poly1305 (AAD)
    S->>S: RKE отправителя и получателя: X25519 ECDH + HKDF-SHA256
    S->>S: подпись конверта Ed25519, fscp1:base64url(JSON)
    S->>API: POST messages { encryptedForReceiver, encryptedForSender }
    API->>API: валидация ТОЛЬКО формы конверта (без расшифровки)

    Note over R: Чтение
    R->>API: GET messages
    API-->>R: fscp1:... (шифртекст)
    R->>R: проверка Ed25519 → unwrap RKE → расшифровка тела
```

Ключевой инвариант: **сервер никогда не видит plaintext** — он хранит и маршрутизирует `fscp1:...` и проверяет только структуру конверта (§4.4). Криптопримитивы: X25519, Ed25519, XChaCha20-Poly1305, HKDF-SHA256, Argon2id, AES-GCM (медиа). Нормативные источники: [`documents/security/fscp.md`](documents/security/fscp.md), [`documents/security/e2e_security.md`](documents/security/e2e_security.md); клиент — [`products/fscp/ts`](products/fscp/ts) (SoT) и [`apps/web/lib/fscp/`](apps/web/lib/fscp); серверный валидатор — [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs).

### 3.3. Realtime-сигналы (новое сообщение/уведомление → UI)

```mermaid
flowchart LR
    Msg["flora-messaging: новое сообщение"]
    Notif["flora-notifications: SSE-хаб + FCM"]
    Sse["SSE GET /api/auth/signals/stream"]
    Sig["@flora/client-core/signals"]
    UI["UI: бейджи, инвалидация кэшей"]
    Fcm["FCM/APNs push (Mobile)"]

    Msg -->|"MessageSentNotifier"| Notif
    Notif --> Sse
    Notif -.-> Fcm
    Sse --> Sig
    Sig --> UI
    Fcm -.-> UI
```

Realtime — **SSE** (in-memory хаб в `flora-notifications`), без WebSocket и брокера. Эндпоинт `GET /api/auth/signals/stream`; heartbeat `: ping` каждые 25 с (§4.6). Клиент получает лёгкие сигналы `message`/`notification`/`typing`/`read`/`presence` и инвалидирует кэши; параллельно — polling счётчиков. На мобильном в release добавляется FCM/APNs.

### 3.4. Регистрация по email и смена email (Auth + Verification)

```mermaid
sequenceDiagram
    participant C as Клиент
    participant API as flora-auth (HTTP)
    participant Auth as flora-auth (application)
    participant V as flora-verification
    participant DB_A as таблицы Auth
    participant DB_V as verification_challenges
    participant SMTP as SMTP

    Note over C,SMTP: Регистрация — begin
    C->>API: POST register { email, password }
    API->>Auth: BeginAsync
    Auth->>V: VerificationChallengePort.begin
    V->>DB_V: INSERT challenge (code hash)
    V->>SMTP: SendEmailVerificationCodeAsync
    V-->>Auth: token, expiresAt, devCode (Development)
    Auth->>DB_A: INSERT PendingRegistration (черновик)
    Auth-->>C: verificationToken (+ devCode)

    Note over C,SMTP: Регистрация — complete
    C->>API: POST verify-registration { token, code }
    API->>Auth: CompleteVerificationAsync
    Auth->>V: validate(token, code)
    V->>DB_V: проверка hash, TTL
    V-->>Auth: Success
    Auth->>DB_A: UserAccount + UserSession, DELETE PendingRegistration
    Auth->>V: cancel (best-effort)
    Auth-->>C: JWT + refresh
```

Верификация **владеет** challenge и SMTP; Auth **владеет** черновиком регистрации (`PendingRegistration`) и финальным аккаунтом. Общей транзакции между модулями нет: сначала коммитится состояние Auth, затем best-effort `cancel` (или TTL).

---

## 4. Нормативные инварианты

Rust-реализация обязана воспроизводить следующее бит-в-бит; проверяется golden-векторами и фикстурами (§7). Источники истины — код и [`documents/`](documents/).

### 4.1. Аутентификация

| Инвариант | Значение | Источник |
| --- | --- | --- |
| JWT | HS256, issuer `Flora.Auth`, audience `Flora.Ecosystem`, access 15 мин, clock skew **1 мин**, секрет ≥32 символов (`Jwt:Secret`) | [`infrastructure/jwt.rs`](products/flora_social/crates/modules/flora_auth/src/infrastructure/jwt.rs) |
| Клеймы токена | `sub`, `email`, `jti`; фактический wire-набор зафиксирован фикстурой | там же |
| Refresh | 64 случайных байта → Base64; ротация: новый `jti`, новый refresh, продление на 7 дней; статус-модель `UserSession` | [`application/refresh.rs`](products/flora_social/crates/modules/flora_auth/src/application/refresh.rs) |
| Пароли | Argon2id: salt 16 B, hash 32 B, **t=4, m=65536 KiB, p=2**, хранение `Base64(salt‖hash)` (не PHC-строка) | [`infrastructure/password.rs`](products/flora_social/crates/modules/flora_auth/src/infrastructure/password.rs) |
| Lockout | 5 неудачных логинов → блок 15 мин | [`application/login.rs`](products/flora_social/crates/modules/flora_auth/src/application/login.rs) |
| TOTP | secret 20 B (Base32), issuer `FLORA`, шаг 30 с, окно ±1 | [`infrastructure/totp.rs`](products/flora_social/crates/modules/flora_auth/src/infrastructure/totp.rs) |

### 4.2. Идентификаторы

- UUID **v7** для новых сущностей (`uuid::Uuid::now_v7()`).
- UUID **v5**: namespace DNS `6ba7b810-9dad-11d1-80b4-00c04fd430c8`; деривации `DmConversationUuid` (`"{min}|{max}|fscp-dm-v1"`, ordinal-сортировка строковых UUID) и `AgreementPublicKeyId` (`"{user}|{epoch}|agreement-v1"`) — байтовый паритет с TS (`products/fscp/ts/src/flora_uuid.ts`).
- GUID в JSON — lowercase, с дефисами.

### 4.3. JSON-сериализация

- camelCase; **null-поля сериализуются явно** — в serde не использовать `skip_serializing_if` на nullable-полях контрактов.
- Даты — ISO 8601 UTC.
- Курсоры пагинации (`nextCursor`) — **opaque-контракт**; формат фиксируется фикстурами по эндпоинтам.
- Формы ошибок (тела 4xx/5xx) — часть контракта.

### 4.4. FSCP (серверная валидация формы конверта)

Сервер не расшифровывает — только структурная валидация `fscp1:base64url(JSON)`: версия=1, лимиты (конверт ≤200k символов, внутренний JSON ≤120k байт, тело ≤64 KB), bootstrap-epoch `00000000-0000-4000-8000-000000000001`, ровно 2 получателя (1:1 DM), `conversationUuid`/`agreementPublicKeyId` через UUID v5 (§4.2), RKE `x25519-hkdf-xchacha20poly1305` (ephemeral 32 B, salt 32 B, nonce 24 B), Ed25519 (pub 32 B, подпись 64 B), совпадение `encryptedForReceiver == encryptedForSender`.

Реализация — [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs); паритет закреплён вектором `fscp-wire-validator-v1.json` (+22 негатива, точные строки ошибок) и тестами [`backend/tests/parity`](backend/tests/parity). Полный golden-транскрипт `fscp-message-transcript-v1.json` проходит клиентский путь на Rust (canonical JSON, Ed25519, RKE unwrap, расшифровка). Гибридный FCS-2 (X25519 + ML-KEM-768) — target `P-FCS2` ([`fscp_v2.md`](documents/security/fscp_v2.md)); v1 retired by ADR-26.

### 4.5. Rate limiting (fixed window, 429)

| Политика | Партиция | Лимит / окно |
| --- | --- | --- |
| `social-login` | IP | 10 / 5 мин |
| `social-register` | IP | 8 / 15 мин |
| `social-verify` | IP | 12 / 15 мин |
| `social-refresh` | IP | 60 / 5 мин |
| `social-account-sensitive` | JWT sub → IP | 10 / 15 мин |
| `social-write` | JWT sub → IP | 60 / 5 мин |
| `social-upload` | JWT sub → IP | 30 / 10 мин |
| `e2e-key-backup-write` | user | 5 / сутки |
| `e2e-recovery-read` | user | 5 / сутки |
| `e2e-challenge` | user | 20 / сутки |

Источники: [`flora_auth/src/http/rate_limit.rs`](products/flora_social/crates/modules/flora_auth/src/http/rate_limit.rs), [`flora_content/src/http/rate_limit.rs`](products/flora_social/crates/modules/flora_content/src/http/rate_limit.rs), [`flora_users/src/http/rate_limit.rs`](products/flora_social/crates/modules/flora_users/src/http/rate_limit.rs). IP-партиция читает первый hop `X-Forwarded-For` — шлюз обязан корректно передавать XFF. Семантика — fixed window, не GCRA.

### 4.6. Realtime (SSE)

`GET /api/auth/signals/stream`: `text/event-stream`, кадр `event: {name}\ndata: {json}\n\n`, heartbeat `: ping\n\n` каждые **25 с**, события `connected` (connectionId), `message`, `notification`, `notification_removed` (`{ notificationUuid, groupKey? }`; companion data-only FCM `type=notification_dismiss` + `tag`), `presence`, `typing` (коалесинг ~1/с), `read` (metadata only). Хаб in-memory (per-user / per-connection каналы), без брокера; presence watch scoped to SSE connection. Клиенты, не понимающие новое событие, его игнорируют (additive).

### 4.7. Заголовки и middleware

- `X-Flora-Client: {platform}/{version}` → при `version < FloraMobile:MinClientVersion` ответ **426** с `{ error, minClientVersion }` ([`client_version.rs`](backend/crates/flora_api/src/client_version.rs)); также используется Notifications для фильтра платформ.
- Порядок конвейера: `CORS → проверка версии клиента → JWT-аутентификация → авторизация → rate limiter`.
- CORS: `FloraWeb:CorsOrigins`, credentials.

### 4.8. Конфигурация

Слои и семантика ASP.NET сохранены: `appsettings.json` → `appsettings.{Environment}.json` → (Development) `appsettings.Local.json` → env-переменные с `__` (`Jwt__Secret`, `ConnectionStrings__FloraDatabase`, `Smtp__Host`, `Media__FfmpegPath`, `Flora__AdminBroadcastToken`, `Push__Firebase__*`, `FloraMobile__MinClientVersion`). Ключи регистронезависимы; каталог переопределяется `FLORA_CONFIG_DIR`; реализация — `flora_shared::config`.

### 4.9. Именование путей

Все пути — `snake_case`, включая `products/` и `apps/`; документация — lowercase (`readme.md`, `agents.md`, `claude.md`), uppercase-варианты для новых файлов запрещены; отображаемые имена и идентификаторы не меняются; обязательные форматы, generated/frozen и замороженные публичные адреса — allowlist; новые пути — с 2026-11-22; существующее дерево — `W6c`/`P6-0`; gate — `check_path_names` с пустым baseline. Детали — §2.8, [`ADR-25`](documents/adr/adr_25_naming_snake_case.md).

---

## 5. Переходная топология (strangler fig, архив)

> Миграция завершена 2026-07-15 (§6.0). Раздел сохранён как история решений и как источник инвариантов §5.3.

### 5.1. Rust-хост как единая точка входа

```mermaid
flowchart LR
    Clients["apps/web (Next proxy) + apps/mobile"] --> Nginx["nginx (VPS)"]
    Nginx --> Gate["flora-api (Rust), единая точка входа"]
    Gate -->|"маршруты"| RustMods["flora-social + модули"]
    Gate -.->|"legacy fallback (выключен)"| DotNet["Flora.API (.NET) — удалён"]
    RustMods --> Db[("PostgreSQL flora_core")]
```

Маршрутизацию ведёт Rust-хост (таблица маршрутов в коде, покрыта тестами), а не nginx по regex-спискам. После Фазы 5 `Gateway:DotnetUpstream` пуст: незаматченные маршруты отвечают 404, .NET-fallback отсутствует.

### 5.2. Межъязыковые порты (история)

Когда модуль уезжал в Rust, а потребители ещё на C#, in-process порт заменялся внутренним gRPC (tonic ⇄ Grpc.AspNetCore), транспорт — localhost, наружу не публиковался. Protos остались в [`infrastructure/flora_grpc/protos/`](infrastructure/flora_grpc/protos).

| Порт | Направление | Жил с фазы | Умер в фазе |
| --- | --- | --- | --- |
| `IVerificationChallengeService` | C# Auth → Rust Verification | 2a | 2b |
| `IUserProfileReadQueries`, `IFollowGraphReader` | C# Content/Notifications → Rust Users | 2b | 3 / 4 |
| `IAccountReadQueries` | C# Notifications → Rust Auth | 2b | 4 |
| `IPublicCommunityFollowingStats` | Rust Users → C# Content | 2b | 3 |

Судьба `flora-grpc-bridge` и protos — открытый вопрос §11.2.

### 5.3. Данные и владение

- Одна БД, одна схема, **нулевая миграция данных**: cutover модуля — флип маршрутов + переключение исполнителя фоновых задач.
- В окно cutover схема модуля **заморожена**; после стабилизации новые миграции пишет только `flora-migrate`, история — в отдельной таблице модуля (`__flora_migrations_<module>`).
- Правило «один писатель на таблицу в каждый момент» соблюдается флипом маршрутов целиком по модулю; фоновые задачи переезжают одновременно с HTTP.
- Откат внутри окна безопасен: схема не менялась.

### 5.4. Соответствие технологий (история)

| Было (.NET) | Стало (Rust) | Примечание |
| --- | --- | --- |
| ASP.NET Core (Kestrel, MVC) | axum + tower + hyper, tokio | SSE и multipart нативно |
| DI-контейнер | Явная композиция + `Arc<AppState>` | §2.4 |
| EF Core + Npgsql (7 DbContext) | sqlx (Postgres, compile-time проверка) | Общий `PgPool`, владение таблицами по модулям |
| EF-миграции (`Flora.Migrations`) | `flora-migrate`: sqlx migrate | Отдельная таблица истории на модуль |
| System.Text.Json (camelCase) | serde/serde_json (`rename_all = "camelCase"`) | §4.3 |
| JwtBearer middleware | jsonwebtoken + tower-слой | HS256, общий секрет — §4.1 |
| Konscious Argon2id | argon2 (RustCrypto) | Формат хранения бит-в-бит — §4.1 |
| Otp.NET (TOTP) | totp-rs | issuer `FLORA`, окно ±1 |
| `RandomNumberGenerator` | rand / getrandom (OsRng) | refresh 64 B, CSRF 32 B, HMAC-key 64 B |
| ASP.NET RateLimiter (fixed window) | Собственный tower-слой fixed window | Семантика — §4.5; GCRA не подходит |
| SSE (`SignalsController`) | axum `Sse` + tokio broadcast per user | Формат кадров и ping — §4.6 |
| FirebaseAdmin SDK (FCM) | FCM HTTP v1: reqwest + gcp_auth | Тот же service-account JSON |
| SMTP-клиент (Verification) | lettre | Секция `Smtp` без изменений |
| ffmpeg через `Process` | ffmpeg через `tokio::process` | Те же `Media:FfmpegPath` / `Media:FfprobePath` |
| `IHostedService` / `BackgroundService` | tokio-задачи + graceful shutdown | Music workers, Verification gRPC |
| Grpc.AspNetCore (`Flora.gRPC`, спящий) | tonic / prost | Мост эпохи миграции — §5.2 |
| `ILogger` | tracing + tracing-subscriber | JSON-логи |
| `Flora.Shared` (`FloraUuid`, `UuidV5`) | `flora-shared` (uuid v5/v7) | Байтовый паритет — §4.2 |
| `TimestampAuditInterceptor` (EF) | Явное `created_at`/`updated_at` в репозиториях | Интерцепторов нет — поле задаётся кодом |

---

## 6. Фазы миграции (архив)

| Фаза | Скоуп | Эндпоинты | ~LOC ушедшего кода | Межъязыковые мосты |
| --- | --- | --- | --- | --- |
| 0 | Фундамент: workspace, шлюз, parity-харнесс, CI | 3 (`/`, `/health`, `/version`) | — | нет |
| 1 | **Music** | 22 | 3.5k | нет |
| 2a | **Verification** | 0 (только порт) | 0.3k | Verification-сервер (Rust) |
| 2b | **Users + Auth** | 35 | 2.6k + доля god-контроллера | users-read, auth-read; content-stats |
| 3 | **Content** (FIRA-F/C) | 39 | 2.5k + доля god-контроллера | все мосты Users/Content умирают |
| 4 | **Messaging + Notifications** (FSCP, SSE, FCM) | 51 | 3.8k + `MessagingController` | все мосты умирают |
| 5 | Вывод .NET, смена тулинга | — | −22k | — |

### 6.0. Статус владения

> Обновляется в том же PR, что и событие. Агенты и люди сверяются с таблицей до правок кода модуля.

| Единица | Владелец сейчас | Статус | Freeze-окно |
| --- | --- | --- | --- |
| Хост / шлюз (`/`, `/health`, `/version`) | **Rust** `flora-api` (:5290) | C# удалён; `Gateway:DotnetUpstream` пуст | — |
| Music | **Rust** | HTTP + workers | — |
| Verification | **Rust** | порт + опциональный tonic | — |
| Users | **Rust** | HTTP + FIRA-P | — |
| Auth | **Rust** | HTTP (login/register/sessions/…) | — |
| Content | **Rust** | HTTP + media/video worker | — |
| Messaging | **Rust** | HTTP + E2E FSM | — |
| Chat Organizer | **Rust** | opaque FSCP-ORG blob store | — |
| Notifications | **Rust** | inbox + SSE + FCM/APNs | — |
| Economy (FEP) | **Rust** (родной) | вне strangler; `Economy:Enabled` | — |

**Фаза 5 завершена (2026-07-15):** проекты `Flora.API`, `Modules/*`, `Flora.Shared`, `Flora.Migrations`, C#-часть `products/flora_social` удалены; CI без `dotnet`; `Validate-Architecture.ps1` снят (остался `validate_architecture_rust.ps1`); protos сохранены.

---

## 7. Стратегия верификации

1. **Golden-вектора (unit):** UUID v5/v7, Argon2 (verify существующих хешей), TOTP, JWT, FSCP-конверты, FIRA-скореры всех четырёх компонентов «кандидат → Score» + позиционные фикстуры постобработки FIRA-F ([`documents/test-vectors/`](documents/test-vectors)). Вектора не редактируются руками; consumer-тесты — [`backend/tests/parity/tests/fira_vectors.rs`](backend/tests/parity/tests/fira_vectors.rs), `fscp_*_vectors.rs`, `fscp_transcript_vectors.rs`.
2. **Contract fixtures (контракт):** `artifacts/contract-fixtures/` → TS-тесты client-core. Rust-интеграционные тесты обязаны выдавать те же формы; набор фикстур — арбитр публичного контракта (§1.2).
3. **Differential/shadow (система):** `flora-diff` (replay GET на два апстрима, семантический дифф) — инструмент эпохи миграции; после Фазы 5 применяется точечно при рискованных изменениях.
4. **Смоки клиентов (e2e):** `npm run ci` (typecheck/lint/test всех workspaces) + ручной прогон Web/Mobile на staging: логин, лента, отправка E2E-сообщения, пуш.
5. **Нагрузочные:** k6/vegeta на горячие маршруты (feed, messages, медиа) и удержание массовых SSE; критерий — p95 и RSS не хуже базлайна.
6. **Conformance движков:** для FGCE — карта §12 спеки и [`products/fgce/tests/conformance`](products/fgce/tests/conformance) (fuzz, benchmark, байтовые фикстуры); для FRC — гейты wasm/wire версий.

---

## 8. Эксплуатация

- **Деплой:** VPS; `flora-api` — systemd-юнит (или контейнер) на внутреннем порту; nginx смотрит на Rust-хост. Канарейка — на уровне таблицы маршрутов/процента, откат — конфиг-флип.
- **Наблюдаемость:** tracing (JSON), access log хоста; метрики латентности per-route, доля 4xx/5xx, удержание SSE.
- **Секреты:** только env (`Jwt__Secret`, `Smtp__*`, `Push__Firebase__*`, `Flora__AdminBroadcastToken`); machine-local — в `local/` (gitignored), см. [`security.md`](security.md).
- **CI:** `npm run ci` (typecheck + lint + test) и cargo-конвейер: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`, [`tools/validate_architecture_rust.ps1`](tools/validate_architecture_rust.ps1).

---

## 9. Технический долг

Актуальное (по убыванию приоритета):

- **Параллельный клиентский слой на вебе.** [`apps/web/lib/fscp/`](apps/web/lib/fscp) (~2.9k строк) и `apps/web/lib/*Api.ts` дублируют логику [`@flora/client-core`](packages/flora_client_core) (`./fscp`, `./api`, `./contracts`). Мобильное приложение консолидировано, веб — нет. Риск: рассинхрон криптопротокола и контрактов. Целевой путь — Rust-клиент по [`next_architecture.md`](next_architecture.md) §8: Stage 2A full committed (W1a+W1b+W2c1a+W2a2+W2b2+W2c2), W2d/chat committed; `W2c1b-security` (non-chat; not gated on W7b2a2) / `W2c1b-chat` (after W7b2a2 canary); `apps/web/lib/fscp` удаляется в `W2c1b-security`; `products/fscp/ts` — `W2c1b-security`; `@flora/client-core`/`packages/flora_design` — W9e; residual отсутствует.
- **FSCP-клиент: SoT в TypeScript.** Rust-крейты `fscp-core`/`fscp-crypto` покрывают серверную валидацию и часть крипто-примитивов; клиентского session FSM (conversation/group/key backup/device recovery) в Rust нет. Это главный блокер перехода клиентов на Rust ([`next_architecture.md`](next_architecture.md)); cutover — атомарный W1a+W1b+W2c1a; canary/TS removal (`W2c1b-chat`) — Stage 2B after W7b2a2 (committed chat consumer); non-chat — `W2c1b-security`.
- **FGCE не подключён.** Ни один shell (`apps/*`) и ни один пакет не ссылается на `fgce`; контракт C ABI v3 существует, интеграции нет.
- **Legacy-маршруты messaging.** [`flora_messaging/src/http/legacy.rs`](products/flora_social/crates/modules/flora_messaging/src/http/legacy.rs) сохраняет старую форму `/api/auth/messages*`; судьба — после перехода веба на Rust-клиент (`next_architecture.md` W7b2a/W7b2b–W7c).
- **Спящая gRPC-инфраструктура.** `flora-grpc-bridge` и protos не имеют потребителей после Фазы 5; Verification использует tonic опционально. Решение — §11.2.
- **Неиспользуемая зависимость.** `tweetnacl` присутствует в [`apps/web/package.json`](apps/web/package.json), но в исходниках не импортируется.
- **Устаревшие описания крейтов.** `description` в `Cargo.toml` модулей всё ещё говорит «переносится в Фазе N» — косметика после Фазы 5.

Исторический долг, закрытый миграцией: god-контроллер `ImportedSocialController` (~3.5k строк) декомпозирован по модулям; `MessagingController` с прямым EF поглощён `flora-messaging`; интерфейсы из `Application` перенесены в `*-contracts`; no-op `Map*ModuleEndpoints` и `Class1.cs`-имена исчезли вместе с C#.

---

## 10. Риски и меры

| Риск | Мера |
| --- | --- |
| Регрессии JSON-сериализации (даты, null, регистр) | Инварианты §4.3, contract fixtures, TS-парсеры как арбитр |
| Числовой паритет FIRA (f64, порядок операций) | Golden-вектора + differential top-K с допуском; формулы переносятся 1:1 |
| Дрейф клиентской криптографии TS ↔ Rust | Один набор test vectors (Rust + `products/fscp/ts`); Web читает через wasm-фасад, parity-тест форка снят вместе с `apps/web/lib/fscp` (P6-3a); запрет «улучшений» при переносе |
| Крупные `bytea`-ответы и память | Стриминг ответов, лимиты размера, мониторинг RSS |
| Два писателя в таблицы модуля при частичном изменении | Владение таблицами по модулям; миграции только через `flora-migrate` |
| SSE-шторм при реконнекте | Heartbeat 25 с, reconnect с backoff, per-user каналы |
| Судьба protos и gRPC-моста | Решение до первого межсервисного выноса (§11.2) |

---

## 11. Решения и открытые вопросы

### 11.1. Закрытые решения (действуют)

- **Миграции** — `sqlx migrate`, история в отдельной таблице на модуль (`__flora_migrations_<module>`); refinery отвергнут: sqlx уже в стеке. Реестр — [`flora_migrate/src/registry.rs`](backend/crates/flora_migrate/src/registry.rs).
- **Пиновка версий** — toolchain в [`rust-toolchain.toml`](rust-toolchain.toml); версии crates объявляются только в `workspace.dependencies`; фактическая пиновка — закоммиченный `Cargo.lock`; CI собирает с `--locked`; `cargo deny` следит за лицензиями, дублями и advisories.
- **Конфиг хоста** — слои и семантика ASP.NET (§4.8), реализация `flora_shared::config`, каталог переопределяется `FLORA_CONFIG_DIR`.

### 11.2. Открытые вопросы

1. **Судьба protos** (`infrastructure/flora_grpc/protos/`) и `flora-grpc-bridge`: контракты будущих микросервисов или архив? До решения новые protos не добавляются.
2. **Legacy-маршруты messaging**: вывод после консолидации веба на client-core либо сохранение как совместимость.
3. **Активация FSCP franking**: включение эмиссии тега после снятия заморозки wire и проверки на golden-векторах.
4. **FCS-2 (PQ hybrid)**: активация решена [`ADR-26`](documents/adr/adr_26_fcs2_only_cutover.md) — FCS-2 only, v1 retired; реализация — `P-FCS2`.

---

## 12. Навигация

| Хочу понять… | Смотреть |
| --- | --- |
| Точку входа и middleware | [`backend/crates/flora_api/src/lib.rs`](backend/crates/flora_api/src/lib.rs), [`routes.rs`](backend/crates/flora_api/src/routes.rs) |
| Как собирается продукт | [`flora_social/src/lib.rs`](products/flora_social/crates/flora_social/src/lib.rs) (`compose_product`) |
| Email-верификация | [`flora-verification`](products/flora_social/crates/modules/flora_verification), порт `VerificationChallengePort` |
| FSCP-валидатор | [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs), [`documents/security/fscp.md`](documents/security/fscp.md) |
| Схему БД и миграции | [`flora-migrate`](backend/crates/flora_migrate), [`src/registry.rs`](backend/crates/flora_migrate/src/registry.rs) |
| Границы и правила | [`agents.md`](agents.md), [`.agents/skills/`](.agents/skills/) |
| E2E-протокол | [`documents/security/fscp.md`](documents/security/fscp.md), [`products/fscp/ts`](products/fscp/ts) |
| Рекомендации | [`documents/fira/fira.md`](documents/fira/fira.md) |
| Поиск | [`documents/fsa/fsa.md`](documents/fsa/fsa.md), [`products/fsa`](products/fsa) |
| Композиция 2D | [`products/fgce/docs/fgce.md`](products/fgce/docs/fgce.md) |
| Будущую Rust-архитектуру | [`next_architecture.md`](next_architecture.md) |
| Правило именования путей | [`ADR-25`](documents/adr/adr_25_naming_snake_case.md), §2.8, §4.9 |
