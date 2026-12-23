# Архитектурная карта Flora.Ecosystem

> Карта системы «с высоты птичьего полёта»: продуктовая топология, границы модулей, потоки данных, нормативные инварианты и эксплуатация. Документ описывает **взаимосвязи**, а не внутренности методов. Нормативные спецификации — в [`documents/`](documents/), правила для разработчиков и агентов — в [`agents.md`](agents.md).

---

## 1. Обзор системы

Flora.Ecosystem — модульная некоммерческая цифровая экосистема. Архитектурно это **модульный монолит** на Rust-хосте плюс набор **равноправных продуктов** под [`products/`](products/).

- **Хост:** [`flora-api`](backend/crates/flora_api) (axum + sqlx + tokio) — единая точка входа: маршрутизация, middleware, проверка версии клиента, CORS, rate limiting, SSE. Бизнес-логики нет.
- **App-продукт:** [`products/flora_social`](products/flora_social) — композиция доменных модулей Social (Auth, Users, Content, Messaging, Chat Organizer, Music, Notifications, Verification).
- **Functional-продукты:** FIRA, FSA, FSCP, FRC, FEP, FGP, FPP, FGCE — headless/embeddable ядра и контракты, не зависящие от Social.
- **Клиенты:** Rust web-шеллы [`apps/social_web`](apps/social_web) (Leptos SSR + wasm) и [`apps/gov_web`](apps/gov_web); переходные Next.js-клиенты [`apps/web`](apps/web) и [`apps/gov`](apps/gov); мобильный клиент [`apps/mobile`](apps/mobile) (Expo/React Native + нативный Rust-core через FFI); статический apex [`apps/www`](apps/www).
- **Данные:** одна PostgreSQL-база, схема `flora_core`; каждый модуль владеет своими таблицами и миграциями.

Стек: Rust 2024 / edition, PostgreSQL, Next.js 16 / TypeScript (переходные web-клиенты), Expo / React Native и Kotlin/Swift + Rust FFI (mobile).

### 1.1. Продуктовая топология

| Класс | Продукты | Суть |
| --- | --- | --- |
| **App** | Flora.Social | Конечное приложение: композиция модулей, HTTP, фоновые workers. |
| **Functional** | FIRA, FSA, FSCP, FRC, FEP, FGP, FPP, Flora.Client, FGCE Trellis | Встраиваемая функция (рекомендации, поиск, крипто, кодеки, экономика, governance, personhood, клиентское ядро, 2D-композиция). |
| **Host** | `backend/crates`, `libs/*`, `apps/_shared/*` | Хост, host-neutral библиотеки, общие shell/UI-подсистемы. |

Правила:
- Functional-продукты **не зависят** от Social и `apps/*`.
- Social и другие App зависят от functional kernels/contracts; связь FIRA → FSA — только данные (`AffinitySnapshot`).
- Взаимодействие модулей Social — через `*-contracts`; прямые импорты внутренних типов чужого модуля запрещены.
- FGCE — отдельный standalone workspace; его ядро (`fgce`) не имеет зависимостей и `unsafe`.

### 1.2. Заморозки и контракты

- **Публичный HTTP-контракт** (пути, формы JSON, статус-коды, заголовки) — заморожен; изменения только через явное решение и обновление фикстур.
- **Схема БД `flora_core`** — владение по модулям; миграции только через [`flora-migrate`](backend/crates/flora_migrate).
- **FSCP wire** — `FCS-2` (`fscpProtocolVersion = 2`, `messageEnvelopeVersion = 2`, `cryptoSuite = "FCS-2"`); v1 выведен из обращения, историческая спека — [`fscp_v1_historical.md`](documents/security/fscp_v1_historical.md).
- **Golden-вектора и contract fixtures** — [`documents/test-vectors/`](documents/test-vectors) и [`artifacts/contract-fixtures/`](artifacts/contract-fixtures) руками не редактируются; только регенерация из эталонной реализации.
- **Именование путей** — `snake_case` для файлов и каталогов; исключения — обязательные форматы инструментов и замороженные идентификаторы/адреса. Гейт — `tools/check_path_names.mjs`.

---

## 2. Workspace и границы

Единый Cargo workspace — корневой [`Cargo.toml`](Cargo.toml) (80 членов). Источник правил зависимостей — [`tools/architecture.toml`](tools/architecture.toml); проверка — [`tools/validate_architecture_rust.ps1`](tools/validate_architecture_rust.ps1).

### 2.1. Структура каталогов

```
backend/
  crates/                  flora_api, flora_shared, flora_migrate, flora_contracts_schema,
                           infrastructure/flora_grpc_bridge
  tests/parity/            golden/parity тесты
libs/                      flora_tokens, flora_trellis, render_contracts, service_auth, view_id
apps/
  _shared/                 server/ (flora-shell), ui/ (flora-ui)
  social_web/              server/ (Leptos SSR), view/, wasm_entry/, messaging_server/
  gov_web/                 server/ (SSR shell)
  web/                     Next.js 16 (переходный Social front-door)
  gov/                     Next.js 16 (переходный Gov front-door)
  mobile/                  Expo / React Native + нативные модули
  www/                     статический apex
  social_desktop/          reserved README-only
  gov_desktop/             reserved README-only
products/
  flora_social/crates/     flora_social + modules/*
  flora_client/crates/     flora-client-* (Rust client core, web/native/ffi, chat, state)
  fscp/crates/ + ts/       FSCP wire/crypto/validator/client + TS-пакет
  fira/ fsa/ fep/ fgp/ fpp/ frc/   functional-продукты
  fgce/                    standalone workspace (fgce, fgce-wasm, bindings)
packages/                  @flora/client-core, @flora/design
documents/                 нормативные спеки, test-vectors, known, design, perf, security
design/                    машиночитаемые токены, сетка, layout-инвентарь
tools/                     валидаторы, генераторы, CI-скрипты, baseline, trellis
scripts/                   dev/deploy/ops скрипты
```

### 2.2. Карта компонентов сервера

| Компонент | Ответственность | Точки входа |
| --- | --- | --- |
| **flora-api** | Конфиг, tracing, CORS, проверка версии клиента, client IP, access log, `/`, `/health`, `/version`, gateway-fallback, guard `/_internal/*` | [`src/lib.rs`](backend/crates/flora_api/src/lib.rs), [`routes.rs`](backend/crates/flora_api/src/routes.rs) |
| **flora-social** | Composition root: сборка роутеров модулей, JWT-слой, фоновые задачи | [`src/lib.rs`](products/flora_social/crates/flora_social/src/lib.rs) |
| **flora-auth** | Аккаунты, Argon2id, JWT/refresh-сессии, 2FA/TOTP, регистрация/смена email, журнал безопасности, rate limit | [`flora_auth`](products/flora_social/crates/modules/flora_auth) |
| **flora-users** | Профили, аватары, граф подписок, приватность, блокировки, presence, FIRA-P | [`flora_users`](products/flora_social/crates/modules/flora_users) |
| **flora-content** | Посты, черновики, комментарии/лайки/репосты/просмотры, сообщества, FIRA-F/C, видео-транскод | [`flora_content`](products/flora_social/crates/modules/flora_content) |
| **flora-messaging** | DM (шифртекст FSCP), диалоги, медиа-ассеты, epochs/key backup/devices, идемпотентность; валидация конверта через `fscp-core` | [`flora_messaging`](products/flora_social/crates/modules/flora_messaging) |
| **flora-chat-organizer** | Opaque FSCP-ORG blob store: папки/архив/mute без чтения plaintext | [`flora_chat_organizer`](products/flora_social/crates/modules/flora_chat_organizer) |
| **flora-music** | Треки, плейлисты, артисты, жанры, аудио-транскод, FIRA-M, workers | [`flora_music`](products/flora_social/crates/modules/flora_music) |
| **flora-notifications** | In-app inbox, FCM/APNs push, SSE-хаб, диспетчер push, preview-конверты | [`flora_notifications`](products/flora_social/crates/modules/flora_notifications) |
| **flora-verification** | Одноразовые email-challenge: код, SHA-256-хеш, SMTP, TTL 15 мин | [`flora_verification`](products/flora_social/crates/modules/flora_verification) |
| **flora-shared** | Низкоуровневые утилиты: UUID v5/v7, конфиг, общие типы; без бизнес-логики | [`flora_shared`](backend/crates/flora_shared) |
| **flora-migrate** | Применение миграций sqlx, отдельная таблица истории на модуль | [`src/registry.rs`](backend/crates/flora_migrate/src/registry.rs) |
| **flora-contracts-schema** | Валидация JSON-схем и фикстур контрактов | [`flora_contracts_schema`](backend/crates/flora_contracts_schema) |
| **flora-grpc-bridge** | Межъязыковой мост переходного периода; protos в [`infrastructure/flora_grpc/protos/`](infrastructure/flora_grpc/protos) | [`flora_grpc_bridge`](backend/crates/infrastructure/flora_grpc_bridge) |

### 2.3. Правила зависимостей

| Crate / группа | Может зависеть от |
| --- | --- |
| `flora-api` | `flora-social`, `flora-shared`, `libs/*` |
| `flora-social` | корни модулей Social, functional `*-runtime`/`*-core` по необходимости, `flora-shared` |
| `flora-<module>` (Social) | свой/чужие `*-contracts`, functional contracts/core, свой crypto, `flora-shared` |
| `*-contracts` | `flora-shared` (Social) или только внешние (functional) |
| functional `*-core` / `*-crypto` / FRC / `fscp-core` / `fira-core` / `fsa-core` | только внешние crates + crates того же functional-продукта |
| functional `*-runtime` | свой crypto/contracts, `flora-shared`, другие functional-contracts |
| `flora-client-api-contracts`, `flora-client-bridge-contracts` | только внешние (generated DTO, без логики) |
| `flora-client-request` | `flora-client-api-contracts`; без I/O |
| `flora-client-state` | только внешние |
| `flora-client-fscp-state` | `flora-client-state`, `fscp-client` |
| `flora-client` | `flora-client-api-contracts`, `flora-client-request`, `flora-client-state` |
| `flora-client-chat` | `flora-client`, `fscp-client`, `flora-client-state`, `flora-client-fscp-state` |
| `flora-client-web` | core/request/state/fscp/state; `chat` — feature; kernels — только адаптеры |
| `flora-client-http` | `flora-client-request`, `flora-client-api-contracts` |
| `flora-client-ffi` | `flora-client-native`, `flora-client-fscp-state`, `flora-client-bridge-contracts`; `chat` — feature |
| `flora-client-native` | `flora-client`, `flora-client-fscp`, functional kernels (адаптеры) |
| `libs/*` | только внешние + `view_id`/`render_contracts`; `flora_tokens → flora_trellis` |
| `apps/_shared/*` | `libs/*`, functional kernels/adapters; не `apps/*` |
| `fgce` | ничего (`[dependencies]` пуст, `unsafe_code = "forbid"`) |
| Любой functional | **не** `flora-social` и не модули Social |

Полная таблица категорий, рёбер, adjacency и запретов — [`tools/architecture.toml`](tools/architecture.toml); CI-гейт — `pwsh ./tools/validate_architecture_rust.ps1`.

### 2.4. Клиентский слой

| Компонент | Роль | Ключевые точки |
| --- | --- | --- |
| **products/flora_client** | Rust-ядро клиента: API/SSR DTO, request-building, state envelope, FSCP state, chat, web wasm, native, FFI | [`crates/flora_client`](products/flora_client/crates/flora_client), [`flora_client_web`](products/flora_client/crates/flora_client_web), [`flora_client_ffi`](products/flora_client/crates/flora_client_ffi) |
| **apps/social_web** | Rust web shell: Leptos SSR (`view`), wasm-entry, messaging server, proxy/auth edge | [`server`](apps/social_web/server), [`view`](apps/social_web/view), [`wasm_entry`](apps/social_web/wasm_entry) |
| **apps/gov_web** | Rust SSR shell гражданского портала | [`server/src`](apps/gov_web/server/src) |
| **apps/web** | Переходный Next.js 16 Social: App Router, прокси `/api/*`, локальный FSCP-слой | [`app`](apps/web/app), [`lib/social_api.ts`](apps/web/lib/social_api.ts), [`lib/fscp`](apps/web/lib/fscp) |
| **apps/gov** | Переходный Next.js 16 Gov (отдельный origin, порт 3001) | [`apps/gov`](apps/gov) |
| **apps/mobile** | Expo / React Native: `(auth)`/`(tabs)`, zustand + react-query, нативные модули, Rust FFI | [`lib/api.ts`](apps/mobile/lib/api.ts), [`lib/session.ts`](apps/mobile/lib/session.ts) |
| **apps/www** | Статический apex `flora-s.net` (`/`, `/health`) | [`apps/www/public`](apps/www/public) |
| **packages/flora_client_core** | TS SDK: REST-транспорт, сессии, контракты, реэкспорт FSCP, сигналы, телеметрия | [`packages/flora_client_core`](packages/flora_client_core) |
| **packages/flora_design** | TS-токены/ассеты дизайна | [`packages/flora_design`](packages/flora_design) |
| **apps/social_desktop**, **apps/gov_desktop** | Reserved: README-only, кода нет | — |

---

## 3. Потоки данных

### 3.1. Аутентифицированный HTTP-запрос (UI → БД)

```mermaid
sequenceDiagram
    participant U as Браузер / Mobile
    participant S as Shell / прокси
    participant A as flora-api (middleware)
    participant C as flora-social (router)
    participant M as модуль (application)
    participant DB as PostgreSQL

    U->>S: fetch /api/... (Bearer JWT или shell session)
    S->>A: проксирование на FLORA_API_UPSTREAM
    A->>A: версия клиента, JWT, rate limit, CORS
    A->>C: маршрутизация
    C->>M: вызов сервиса модуля (Contracts)
    M->>DB: sqlx-запрос (свои таблицы)
    DB-->>M: строки
    M-->>C: DTO
    C-->>A: JSON (camelCase)
    A-->>S: HTTP-ответ
    S-->>U: JSON / SSR-страница
```

Веб по умолчанию ходит на собственный origin (`/api/*`); shell/Next проксирует на `flora-api`. Мобильный обращается к API напрямую. При истечении access-токена — single-flight `refresh`.

### 3.2. FSCP v2 (FCS-2) — отправка и чтение E2E-сообщения

```mermaid
sequenceDiagram
    participant S as Отправитель (flora-client / fscp)
    participant API as flora-api / flora-messaging
    participant R as Получатель (flora-client / fscp)

    S->>API: регистрация устройства / bundle (X25519 + ML-KEM-768, Ed25519 + ML-DSA-65)
    API-->>S: epoch/device state
    S->>API: GET bundle получателя
    API-->>S: UserDeviceKey v2 + one-time pre-keys
    S->>S: PQXDH handshake, Double Ratchet, XChaCha20-Poly1305
    S->>API: POST messages (шифртекст recipients[])
    API->>API: структурная + гибридная подпись, без расшифровки
    R->>API: GET messages
    API-->>R: шифртекст
    R->>R: проверка подписи → ratchet unwrap → расшифровка
```

Ключевой инвариант: **сервер никогда не видит plaintext** — хранит и маршрутизирует шифртекст, проверяет только структуру и подписи. Крипто-стек `FCS-2`: гибрид `X25519 + ML-KEM-768`, `Ed25519 + ML-DSA-65`, `XChaCha20-Poly1305`, `HKDF-SHA-256`, `Argon2id`, `SHA-256` transcript, `SHA-512` safety number, 24-словный recovery, `XChaCha20-Poly1305` STREAM для медиа. Нормативные источники: [`fscp_v2.md`](documents/security/fscp_v2.md), [`e2e_security.md`](documents/security/e2e_security.md), [`franking.md`](documents/security/franking.md), [`groups_and_organizer.md`](documents/security/groups_and_organizer.md); TS-пакет — [`products/fscp/ts`](products/fscp/ts); серверный валидатор — [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs).

### 3.3. Realtime-сигналы

```mermaid
flowchart LR
    Msg["flora-messaging: новое сообщение"]
    Notif["flora-notifications: SSE-хаб + FCM/APNs"]
    Sse["SSE GET /api/auth/signals/stream"]
    Sig["клиентские signals"]
    UI["UI: бейджи, инвалидация кэшей"]
    Push["FCM / APNs"]

    Msg -->|"MessageSentNotifier"| Notif
    Notif --> Sse
    Notif -.-> Push
    Sse --> Sig
    Sig --> UI
    Push -.-> UI
```

Realtime — **SSE** (in-memory хаб в `flora-notifications`), без WebSocket и брокера. Heartbeat `: ping` каждые 25 с; события `connected`, `message`, `notification`, `notification_removed`, `presence`, `typing`, `read`. Клиенты, не понимающие новое событие, его игнорируют (additive). На мобильном в release добавляется FCM/APNs (data-only, без plaintext preview).

### 3.4. Регистрация по email и смена email

Auth владеет черновиком регистрации (`PendingRegistration`) и аккаунтом; Verification владеет challenge (код, SHA-256-хеш, SMTP, TTL 15 мин) и `verification_challenges`. Общей транзакции между модулями нет: сначала коммитится состояние Auth, затем best-effort `cancel` (или TTL).

---

## 4. Нормативные инварианты

Rust-реализация воспроизводит контракт бит-в-бит; проверяется golden-векторами и фикстурами.

### 4.1. Аутентификация

| Инвариант | Значение | Источник |
| --- | --- | --- |
| JWT | HS256, issuer `Flora.Auth`, audience `Flora.Ecosystem`, access 15 мин, clock skew **1 мин**, секрет ≥32 символов (`Jwt:Secret`) | [`infrastructure/jwt.rs`](products/flora_social/crates/modules/flora_auth/src/infrastructure/jwt.rs) |
| Refresh | 64 случайных байта → Base64; ротация: новый `jti`, новый refresh, продление на 7 дней; статус-модель `UserSession` | [`application/refresh.rs`](products/flora_social/crates/modules/flora_auth/src/application/refresh.rs) |
| Пароли | Argon2id: salt 16 B, hash 32 B, **t=4, m=65536 KiB, p=2**, хранение `Base64(salt‖hash)` | [`infrastructure/password.rs`](products/flora_social/crates/modules/flora_auth/src/infrastructure/password.rs) |
| Lockout | 5 неудачных логинов → блок 15 мин | [`application/login.rs`](products/flora_social/crates/modules/flora_auth/src/application/login.rs) |
| TOTP | secret 20 B (Base32), issuer `FLORA`, шаг 30 с, окно ±1; at-rest — `v1:<keyId>:<nonce_b64>:<ct_b64>` (XChaCha20-Poly1305, AAD к `user_uuid`), кольцо `Auth:TotpKeyRing` | [`flora_auth`](products/flora_social/crates/modules/flora_auth) |

### 4.2. Идентификаторы и JSON

- UUID **v7** — новые сущности; UUID **v5** — производные (`DmConversationUuid`, `AgreementPublicKeyId`, device-key ids); GUID в JSON — lowercase с дефисами.
- JSON — camelCase; **null-поля сериализуются явно** (без `skip_serializing_if` на nullable-полях контрактов); даты — ISO 8601 UTC; курсоры пагинации — opaque-контракт; формы 4xx/5xx — часть контракта.

### 4.3. FSCP (серверная валидация)

Сервер не расшифровывает: структурная валидация конверта v2, проверка гибридных подписей (Ed25519 + ML-DSA-65), лимиты размеров, согласованность epoch/device/bundle, идемпотентность и replay-защита. Неизвестные suite/версии — fail closed; downgrade на v1 запрещён. Нормативная спека — [`fscp_v2.md`](documents/security/fscp_v2.md); реализация — [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs) + [`flora-messaging`](products/flora_social/crates/modules/flora_messaging).

### 4.4. Rate limiting (fixed window, 429)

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

Реализация — tower-слой fixed window в модулях; IP-партиция читает первый hop `X-Forwarded-For` (шлюз обязан передавать XFF корректно).

### 4.5. Realtime (SSE)

`GET /api/auth/signals/stream`: `text/event-stream`, кадр `event: {name}\ndata: {json}\n\n`, heartbeat `: ping\n\n` каждые **25 с**, события additive. Хаб in-memory (per-user / per-connection каналы), без брокера; presence scoped to SSE connection.

### 4.6. Заголовки, конфигурация, пути

- `X-Flora-Client: {platform}/{version}` → при `version < FloraMobile:MinClientVersion` ответ **426** `{ error, minClientVersion }`; также фильтр платформ для push.
- Порядок конвейера: `CORS → проверка версии клиента → JWT-аутентификация → авторизация → rate limiter`.
- Конфигурация: `appsettings.json` → `appsettings.{Environment}.json` → (Development) `appsettings.Local.json` → env с `__` (`Jwt__Secret`, `ConnectionStrings__FloraDatabase`, `Smtp__Host`, `Media__FfmpegPath`, `Flora__AdminBroadcastToken`, `Push__Firebase__*`, `FloraMobile__MinClientVersion`). Ключи регистронезависимы; каталог — `FLORA_CONFIG_DIR`; реализация — `flora_shared::config`.
- Пути — `snake_case`, документация — lowercase (`readme.md`, `agents.md`); гейт — `tools/check_path_names.mjs`.

---

## 5. Верификация

1. **Golden-вектора:** UUID v5/v7, Argon2, TOTP, JWT, FSCP/FCS-2, FIRA-скореры и постобработка, FSA, FGP/FPP, FEP — [`documents/test-vectors/`](documents/test-vectors); consumer-тесты — [`backend/tests/parity`](backend/tests/parity) и продуктовые крейты.
2. **Contract fixtures и схемы:** [`artifacts/contract-fixtures/`](artifacts/contract-fixtures), [`artifacts/contracts/`](artifacts/contracts); валидатор — `cargo run -p flora-contracts-schema --locked -- check`; schema-diff codegen — `-- generate --check`.
3. **Rust-гейты:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo deny check`, `pwsh ./tools/validate_architecture_rust.ps1`.
4. **JS/TS-гейты:** `npm run ci` (doc-lint, path-names, chat-fscp, typecheck, lint, test), отдельные CI-джобы для `apps/web`, `apps/gov`, allowlist-гейтов TS/JS/native-bridge, feature-matrix, fscp-purity, supply-chain.
5. **Trellis/layout:** `cargo test -p flora-trellis`; `node tools/trellis/cli.mjs --job coverage|validate|drift|conformance`; committed routes — [`documents/committed_routes.md`](documents/committed_routes.md), машиночитаемый инвентарь — [`design/layout/committed_routes.json`](design/layout/committed_routes.json).
6. **Smoke/e2e:** ручной прогон Web/Mobile на staging (логин, лента, отправка E2E-сообщения, push); Android — device evidence в продуктовых docs.
7. **Производительность:** профили и бюджеты — [`documents/perf/budgets.md`](documents/perf/budgets.md), протокол — [`baseline_protocol.md`](documents/perf/baseline_protocol.md), инструмент — [`tools/baseline`](tools/baseline).

---

## 6. Эксплуатация

- **Деплой:** VPS; `flora-api` — systemd-юнит/контейнер на внутреннем порту; nginx смотрит на хост. Сборка/деплой — `scripts/` (`deploy_flora_social.ps1`, `deploy_flora_gov.ps1`, `mobile_release_android.ps1`). Релизный чек-лист — [`documents/ecosystem/release.md`](documents/ecosystem/release.md).
- **Наблюдаемость:** tracing (JSON), access log хоста; метрики латентности per-route, доля 4xx/5xx, удержание SSE.
- **Секреты:** только env/secret store (`Jwt__Secret`, `Smtp__*`, `Push__Firebase__*`, `Flora__AdminBroadcastToken`, `Auth__TotpKeyRing__*`); machine-local — `local/` (gitignored), см. [`security.md`](security.md). В репозиторий и логи секреты не попадают.
- **Известные ограничения и открытые проблемы:** [`documents/known/security.md`](documents/known/security.md) — нормативный реестр; [`security.md`](security.md) — политика disclosure и posture.

---

## 7. Навигация

| Хочу понять… | Смотреть |
| --- | --- |
| Точку входа и middleware | [`backend/crates/flora_api/src/lib.rs`](backend/crates/flora_api/src/lib.rs), [`routes.rs`](backend/crates/flora_api/src/routes.rs) |
| Как собирается Social | [`flora_social/src/lib.rs`](products/flora_social/crates/flora_social/src/lib.rs) |
| FSCP v2 / FCS-2 | [`documents/security/fscp_v2.md`](documents/security/fscp_v2.md), [`products/fscp`](products/fscp), [`fscp-core`](products/fscp/crates/fscp_core/src/lib.rs) |
| E2E-платформу, epochs, backup, devices | [`documents/security/e2e_security.md`](documents/security/e2e_security.md) |
| Franking и жалобы | [`documents/security/franking.md`](documents/security/franking.md) |
| Группы и органайзер чатов | [`documents/security/groups_and_organizer.md`](documents/security/groups_and_organizer.md) |
| Схему БД и миграции | [`backend/crates/flora_migrate`](backend/crates/flora_migrate) |
| Рекомендации FIRA | [`documents/fira/fira.md`](documents/fira/fira.md) |
| Поиск FSA | [`documents/fsa/fsa.md`](documents/fsa/fsa.md), [`products/fsa`](products/fsa) |
| Кодеки FRC | [`documents/codecs/codecs.md`](documents/codecs/codecs.md), [`products/frc`](products/frc) |
| FGCE Trellis | [`products/fgce/docs/fgce.md`](products/fgce/docs/fgce.md), [`documents/fgce/fgce.md`](documents/fgce/fgce.md) |
| Дизайн, сетка, layout | [`documents/design/flora_grid.md`](documents/design/flora_grid.md), [`documents/design/client_trellis.md`](documents/design/client_trellis.md) |
| Правила разработки и агентов | [`agents.md`](agents.md), [`documents/zed.md`](documents/zed.md), [`.agents/skills/`](.agents/skills/) |
| Открытые проблемы | [`documents/known/security.md`](documents/known/security.md) |
