# P7-1a — W9a core/FFI/bridge — early slice — evidence

## Slice P7-1a (first) — bridge contract + FFI ABI core (2026-11-26)

- **Вход:** HEAD `346468d` (`p6-4`), дерево чистое. Production cutover/G2/P4/P5/P6 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire/эпохи/backup/БД не менялись;
  chat feature не включалась; Kotlin/Swift glue и cross-build не появлялись.
- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P7-1a | W9a FFI/bridge early slice (first) | opencode/go/deepseek-v4.1-flash (in-thread) |
  done (agent part; Kotlin/Swift glue, FSCP facade parity, cross-build, latency — residual) |
  гейты ниже | bridge.schema.json 9 $defs; 3 new crates (79); FFI ABI v1; bounded queue/
  backpressure/snapshot; C header

### Что сделано

| Часть | Изменение |
| --- | --- |
| Bridge contract | `artifacts/contracts/bridge/bridge.schema.json` (`x-bridge-version: 1`, `$defs` only): `BridgeHandshake` (field-for-field the published `bridge_abi_version` envelope), `BridgeStateKind`, `BridgeSessionStatus`, `BridgeCommandStatus`, `SessionStateDto`, `DropCountersDto`, `StateSnapshotRequest`, `StateSnapshotDto`, `CommandResultDto`. 16 fixtures. |
| Generator | `flora-contracts-schema`: `BRIDGE_SCHEMA` + 16 fixture constants, `assert_bridge_contract` (closed objects, enum vocabularies, JS-safe `uint64` counters, `kinds` array bounds), `check_bridge_contract_fixtures`, generated Rust target; `instance.rs` learns `minItems`/`maxItems`/`uniqueItems` (fail-closed subset grows with the contract). |
| Contracts crate | `flora-client-bridge-contracts` — generated-only DTO copy (`src/generated/bridge.rs`, checked in), constants `BRIDGE_ABI_VERSION = 1` / `BRIDGE_SCHEMA_VERSION = 1`; no workspace deps, no logic. |
| Native crate | `flora-client-native` — `NativeClock` (`SystemTime`, saturating), `NativeRng` (`getrandom`; jitter-only with documented splitmix fallback), `NativeTelemetry` counters, `MemoryTokenStore`; re-exports the core surface the FFI may reach. |
| FFI crate | `flora-client-ffi` (`cdylib`/`staticlib`/`rlib`) — `ffi_abi_version`/`ffi_subscribe`/`ffi_unsubscribe`/`ffi_poll_events`/`ffi_command`/`ffi_cancel`; `#[repr(C)] FfiEnvelope` (24 bytes); commands `bridge.handshake`, `state.snapshot`, `session.sign_out`, `bridge.ping`; events `bridge.ready`, `session.state`, `state.snapshot`, `command.completed`, `metrics.dropped`; bounded queue (64), coalescing for state/snapshot, latest-wins metrics with counters, `FFI_BACKPRESSURE` for completions, duplicate `request_id` replay window (4096), wake-only callback thread, `catch_unwind` at every boundary. C mirror `include/flora_client_ffi.h`. |
| Architecture | `Cargo.toml` members; `tools/architecture.toml` `[[crate]]` rows + `[abi.bridge]` → `existing` + stale `flora-client-host` adjacency row removed (ADR-22 had removed the crate); `architecture_docs.py --write` regenerated the registry (79 existing + 0 planned). |

### Архитектурное решение

- **Bridge DTO — generated contract, FFI envelope — ABI.** `artifacts/contracts/bridge` остаётся SoT
  для command/event payloads; Rust-копия приходит из генератора. `#[repr(C)]`-конверт, числовые
  kinds и delivery policy — ABI `flora-client-ffi` (`next_architecture.md` §5, ABI-исключение), а
  не доменный контракт: Kotlin/Swift не парсят заголовок как DTO.
- **Handshake остаётся опубликованным конвертом.** `BridgeHandshake` повторяет
  `bridge_abi_version`/`ui_build_id` (snake_case, W0b-фикстуры), поэтому UI, собранный под другую
  ABI-версию, получает `rejected` + `-10` и не понижается до совместимого режима.
- **Process-wide runtime.** Сигнатуры `ffi_abi.md` §1–§2 не несут handle, поэтому состояние —
  синглтон за `OnceLock<Mutex<Runtime>>`; callback-wake выполняется на выделенном потоке без
  удержания lock, `ffi_poll_events` — единственный reader, очередь ограничена.
- **Lossless-политика.** `session.state`/`state.snapshot` держат максимум одну копию (новая
  заменяет старую, `criticalCoalesced`), `command.completed` не теряется: при полной очереди
  команда возвращает `FFI_BACKPRESSURE`, повтор идемпотентен по `request_id`; `metrics.dropped`
  — latest-wins с `droppableDropped`. Snapshot несёт `generation`; разрыв — сигнал resync.
- **FFI видит ядро только через native.** Adjacency запрещает ребро `flora-client-ffi →
  flora-client`; compositor `flora-client-native` реэкспортирует разрешённый surface
  (`SessionController`, порты, token seam), FFI не обходит слой.
- **Секретов на границе нет.** События несут token-free `SessionStateDto`, счётчики и контрактные
  DTO; токены/ключи не пересекают bridge (`ffi_abi.md` §6). `MemoryTokenStore` — процесс-локальный,
  OS keystore — host glue.

### Границы

- Новых крейтов: 3 (**76 → 79**); `tools/architecture.toml` обновлён в том же срезе;
  validator — 79 crates. `flora-client-host` не создавался (удалён ADR-22).
- Публичные HTTP-контракты, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не
  менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; i18n не менялся.
- `apps/*`, route table, nginx, CSP не менялись; chat feature зарезервирована без поверхности.
- `/flora-fscp-e2e` не требовался (wire не тронут); `/apps-web-grid-placement` не требовался (UI нет).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2781 passed, 0 failed, 7 ignored** (+41) |
| `cargo test -p flora-client-ffi` | 22 (19 boundary/queue + 3 ABI layout) |
| `cargo test -p flora-client-bridge-contracts` | 9 |
| `cargo test -p flora-client-native` | 5 |
| `cargo test -p flora-contracts-schema` | 55 |
| `cargo run -p flora-contracts-schema -- check` | 11 схем well-formed; bridge green приняты, red отклонены |
| `cargo run -p flora-contracts-schema -- generate --check` | 19 артефактов совпадают |
| `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| `python tools/architecture_docs.py --check` | 79 existing + 0 planned; 29 decisions in sync |
| `node tools/check_path_names.mjs` | ok (2939 paths; baseline 0) |
| `node tools/doc_lint.mjs` | 136 files, 0 broken links, 0 numeric/cross-doc violations |
| `cargo deny check` | advisories/bans/licenses/sources ok |

Не прогонялись (не затронуто): wasm32 `chat` clippy (web/wasm не менялся), `npm run ci`/typecheck
(TS не менялся), `bridge_e2e`/`hydration_e2e` (маршрутов и UI нет), Android/iOS cross-build
(нет NDK/Xcode на хосте) — residual W9a host.

### Residual

- **Kotlin/Swift generated DTO и host glue** (Expo native module / JNI / Swift поверх C ABI),
  `bridge_abi_version`/`ui_build_id` handshake на живом хосте — следующий срез W9a.
- **Cross-build:** `cargo build -p flora-client-ffi --target aarch64-linux-android` /
  `--target aarch64-apple-ios`, Gradle/Xcode — требуют NDK/Xcode/macOS; на Windows невыполнимы.
- **FSCP facade parity vs TS на Expo/RN** и `legacy_state_migration` §3 native fixtures требуют
  ребра `flora-client-native → flora-client-fscp` в adjacency (ADR-памятка) — следующий срез;
  без этого P6-3a остаётся на P7-1a или записанном ADR exception (§15).
- **Async commands/transport** (login/refresh/SSE в ядре), `bridge-background` schema, cancel
  in-flight команды, event latency на `mobile-ref` — следующие срезы.
- **TS/Kotlin/Swift codegen** bridge DTO: сегодня checked-in только Rust.
- OS keystore adapter (Android Keystore/StrongBox, iOS keychain) — host glue; `MemoryTokenStore`
  переживает только процесс.
- `chat` feature surface — W9c2; push/deep-link — P7-2; store packaging — W9d.
- **P7-1a не закрыт**; P6-3a entry (FFI/bridge parity или recorded ADR exception) не объявлен;
  изменения волны не закоммичены.

## Slice P7-1a (second) — native FSCP facade — 2026-11-26

- **Вход:** HEAD `49ac14f` (`dec`), дерево чистое. Production cutover/G2/P4/P5/P6 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire/эпохи/backup/БД/i18n не менялись;
  chat feature не включалась; bridge schema/ABI, FFI command/event `kind`-номера и C header не
  менялись; Kotlin/Swift glue и cross-build не появлялись.
- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P7-1a | W9a FFI/bridge early slice (second: native FSCP facade) |
  opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; FFI commands/transport, Kotlin/
  Swift glue, cross-build, native state store — residual) | гейты ниже | native→fscp edge;
  facade composition; fail-closed CSPRNG; 9 parity fixtures`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Adjacency | `tools/architecture.toml` `[flora_client_adjacency.crates]`: `flora-client-native` → `flora-client-fscp` (facade composition). Нормативные доки синхронизированы: `next_architecture.md` §8.1 (строка `flora-client-native`, правило «FSCP — только у…») и `architecture.md` §2.3. |
| Facade | `flora-client-native`: `fscp` module — `NativeProfileStore` (`KeyStorage` поверх `Mutex<BTreeMap>`; token-free `NativeProfileSummary`, без выдачи private halves), `NativeSleeper` (OS timer), `NativeOwnerGate` (`OwnerSerializer` для single-threaded FFI worker), `NativeFscpFacade<A: E2eApi>` с `resolve` / `sync_on_login` / `ensure_key_backup` / `check_epoch` / `load`/`persist`/`has`/`clear` material. `api()` — read-only доступ к host transport. |
| Entropy | `NativeCryptoRng`: `getrandom`-only, fail-closed (panic на отказе OS CSPRNG → `catch_unwind`/`panic=abort` на FFI-границе), потому что `flora-client-fscp` выводит identity keys из `Rng`-порта. `NativeRng` остаётся jitter-источником core (splitmix-fallback) — doc исправлен. |
| Surface | `flora-client-fscp`: `normalize_owner` стал `pub` (single source правила `trim().toLowerCase()` для platform-адаптеров; поведение не менялось). |
| Tests | `flora-client-native/tests/fscp_facade.rs` — 9 фикстур через реальный orchestration с fake host transport: matching profile → `ready`; forced restore из password backup; wrong password → пустой store; transient без локального материала не теряется (1 attempt); sync uploads missing backup; healthy backup `unchanged`; no password `no_password`; `reUnlockRequired`; clear one/all. |

### Архитектурное решение

- **D-P7-1a-2 — FSCP facade живёт в native, не в FFI.** FFI видит ядро только через
  `flora-client-native` (та же причина, по которой adjacency запрещает `flora-client-ffi →
  flora-client`); добавлено единственное ребро `native → fscp`. Правило §8.1 обновлено явно:
  `flora-client-native` — композитор FSCP-оркестрации для Mobile, сам FSCP-state остаётся у
  `flora-client-fscp-state`/`flora-client-fscp`. FFI command/event surface не расширялась: async
  transport-команды — следующий срез.
- **D-P7-1a-3 — fail-closed ключевой CSPRNG.** `flora-client-fscp` берёт identity keys из
  `flora_client::Rng`; поэтому FSCP-facade использует `NativeCryptoRng` (только OS источник,
  отказ = остановка операции), а не jitter-совместимый `NativeRng` со splitmix-fallback. Паника
  не пересекает `extern "C"`; при `panic=abort` процесс завершается — оба исхода fail-closed.
- **Owner gate.** `OwnerSerializer`-контракт разрешает direct-run для single-threaded platform;
  FFI runtime сериализует команды на одном worker, поэтому `NativeOwnerGate` — direct-run, а
  multi-threaded host подаёт свой gate через тот же порт.
- **Sleeper.** Отдельного reactor нет: `NativeSleeper` спит polling thread. Это допустимо только
  на FFI worker (команды не идут с UI-потока, `ffi_abi.md` §2); host с общим executor подаёт
  собственный `Sleeper`.

### Границы

- Новых крейтов нет (**79**); `tools/architecture.toml` — только adjacency-строка; validator 79.
- Публичные HTTP-контракты, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не
  менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; bridge schema/ABI не менялись;
  i18n не менялся; `apps/*`, route table, nginx, CSP не менялись.
- `/flora-fscp-e2e` не требовался (wire не тронут); `/apps-web-grid-placement` не требовался
  (UI нет).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2791 passed, 0 failed, 7 ignored** (+10; 242 targets) |
| `cargo test -p flora-client-native` | 6 unit + **9** facade fixtures |
| `cargo test -p flora-client-fscp` | 160 (12 targets), unchanged |
| `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| `python tools/architecture_docs.py --check` | 79 existing + 0 planned; 29 decisions in sync |
| `node tools/check_path_names.mjs` | ok (2942 paths; baseline 0) |
| `node tools/doc_lint.mjs` | 137 files, 0 broken links, 0 numeric/cross-doc violations |
| `cargo deny check` | advisories/bans/licenses/sources ok |

Не прогонялись (не затронуто): wasm32 `chat` clippy, `npm run ci`, `bridge_e2e`/`hydration_e2e`,
Android/iOS cross-build — TS/маршруты/UI/host-инструменты не менялись.

### Residual

- **FFI command surface** для FSCP (async commands, host HTTP seam, `transport.request`/
  `transport.response`, latency) — следующий срез W9a; bridge schema/ABI additive bump тогда же.
- **Native-adapter `legacy_state_migration` §3 fixtures** (файл/secure-store `StateStore` +
  `AeadAdapter`) — host glue/W9a; чистая план/apply-логика уже покрыта в
  `flora-client-fscp-state` (in-memory store).
- **Kotlin/Swift DTO codegen и host glue**, cross-build `aarch64-linux-android`/
  `aarch64-apple-ios`, Gradle/Xcode — требуют host-инструментов; на Windows невыполнимы.
- OS keystore adapter (Android Keystore/StrongBox, iOS keychain) — host glue; `NativeProfileStore`
  и `MemoryTokenStore` живут только процесс.
- `chat` feature surface — W9c2; push/deep-link — P7-2; store packaging — W9d.
  **P7-1a не закрыт; P6-3a entry не объявлен; изменения волны не закоммичены.**

## Slice P7-1a (third) — async FSCP commands + host transport seam — 2026-11-26

- **Вход:** HEAD `a6ee228` (`p7-1a-2`), дерево чистое. Production cutover/G2/P4/P5/P6 exit не
  объявлялись; `apps/web`/`apps/gov`/nginx/route table/FSCP wire/эпохи/backup/БД/i18n не менялись;
  chat feature не включалась; Kotlin/Swift glue и cross-build не появлялись; adjacency не менялась.
- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P7-1a | W9a async FSCP commands + host transport seam (third) |
  opencode/go/deepseek-v4.1-flash (in-thread) | done (agent part; Kotlin/Swift glue, cross-build,
  material lifecycle commands, latency — residual) | гейты ниже | bridge schema v2 (15 $defs,
  19 fixtures); 3 async commands; transport.request/response; worker + bounded backpressure`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Bridge schema | `bridge.schema.json` → `x-bridge-version: 2`: 8 объектов и 7 enums async-поверхности (`BridgeTransportRequestDto`/`BridgeTransportResponseDto`, `FscpResolveRequest`/`FscpSyncOnLoginRequest`/`FscpCheckEpochRequest`, `FscpBootstrapResultDto`/`FscpBootstrapEventDto`/`FscpEpochEventDto`, `BridgeTransportOperation`/`Outcome`, `BridgeFscpBootstrapStatus`/`FailureClass`/`PendingOperation`/`BackupSkipReason`/`EpochStatus`). 19 новых фикстур. v1-определения, номера команд/событий и layouts не менялись. |
| Generator | `flora-contracts-schema`: инвентарь bridge 6→14 объектов, 3→10 enums, 5→15 счётчиков; `x-bridge-version` 2; `assert_bridge_async_surface` (operation/outcome `$ref`, `status` nullable 100..=599, bootstrap/epoch-связи, запрет credential-подобных имён полей); 19 accept/reject-фикстур; generated Rust перегенерирован (`generate --check` 19 artifacts). |
| Contracts crate | `flora-client-bridge-contracts`: `BRIDGE_SCHEMA_VERSION = 2` (ABI остаётся 1 — изменение additive), реэкспорт 15 новых DTO/enums, 4 новых теста (transport request/response, bootstrap event, epoch verdict). |
| Native | `flora-client-native::transport`: `HostTransport` (закрытая таблица из 6 операций; `subject` только для peer-key; body — JSON-текст), `FscpTransportResponse`/`FscpTransportFailure`, `NativeE2eApi<T>` с parity-маппингом (`2xx` + пустое тело → `Null`, non-2xx → `TransportError::Status`, `404` peer-key → `None`, network/timeout/protocol → transport taxonomy). Реэкспорт FSCP outcome-словаря для FFI; `serde_json` — runtime-зависимость. 4 теста. |
| FFI ABI | `abi.rs`/C header: события 6–8 (`transport.request`, `fscp.bootstrap`, `fscp.epoch`), команды 5–8 (`fscp.resolve`, `fscp.syncOnLogin`, `fscp.checkEpoch`, `transport.response`), `FFI_FSCP_ERROR = -11`, `FFI_ASYNC_INFLIGHT_LIMIT = 8`, `FFI_TRANSPORT_TIMEOUT_MS = 30_000`. |
| FFI runtime | `runtime.rs`: async-команды валидируют payload и исполняются worker-ом (`ffi_command` не блокируется), in-flight set + limit → `FFI_BACKPRESSURE`, `transport.response` маршрутизируется к ожидающему вызову (неизвестный `transportId` → `FFI_UNKNOWN_REQUEST`), `ffi_cancel` → `cancelled` без результата, `session.sign_out` отменяет in-flight. Completed-replay расширен: result-событие + completion повторяются вместе. |
| FFI async engine | `async_engine.rs`: один worker-поток (`flora-ffi-worker`) с `block_on` и honest waker; `FfiTransport` эмитит `transport.request` и ждёт `transport.response` (condvar, 200 ms-срезы, timeout 30 s, отмена по `request_id`); bounded emit 2 s → исход остаётся replayable; маппинг outcome-словаря в bridge DTO (без приватного материала: только `hasLocalMaterial`/публичные ключи). |
| Tests | FFI 22 → 32: resolve/sync/epoch через реальный host-ответ, transport failure → `transient_error`, cancel in-flight без result-события, unmatched `transportId`, аргументные/shape-отказы, in-flight limit + cancel-дренаж, replay `requestId`. Native 6 → 10; bridge contracts 9 → 13. |

### Архитектурное решение

- **D-P7-1a-4 — транспорт = таблица операций, не URL.** Ядро называет `BridgeTransportOperation`,
  host glue владеет origin/путём/авторизацией и HTTP-таймаутом. В payload нет токенов, ключей и
  cookies; генератор отклоняет credential-подобные имена полей. Это сохраняет правило «FFI видит
  ядро только через native» и не даёт ядру управлять произвольными сетевыми адресами.
- **D-P7-1a-5 — асинхронные команды на одном worker-потоке.** `ffi_abi.md` §2 запрещает блокировать
  UI-поток, поэтому `fscp.*` валидируются и ставятся в очередь, а исполняются worker-ом (FSCP-
  оркестрация сериализована, `NativeOwnerGate` остаётся direct-run). Bounded in-flight (8) +
  `FFI_BACKPRESSURE` вместо неограниченной очереди.
- **D-P7-1a-6 — результат и completion replayable.** Типизированный исход приходит событием
  (`fscp.bootstrap`/`fscp.epoch`) непосредственно перед `command.completed`; оба записываются в
  completed-window. Отмена отбрасывает результат; при переполнении очереди исход не теряется
  молча, а остаётся replayable по `request_id`.
- **D-P7-1a-7 — ABI остаётся 1.** Новые события/команды additive: существующие номера, payload и
  layouts не менялись, старый UI продолжает работать; revision схемы (`BRIDGE_SCHEMA_VERSION = 2`)
  версионируется отдельно от ABI handshake.

### Границы

- Новых крейтов нет (**79**); `tools/architecture.toml`/adjacency не менялись — FFI по-прежнему
  видит ядро только через `flora-client-native`.
- Публичные HTTP-контракты, схема БД, FSCP wire/эпохи/backup/franking/группы и векторы не
  менялись; `products/fscp/ts`/`apps/web/lib/fscp` не тронуты; i18n не менялся; `apps/*`, route
  table, nginx, CSP не менялись; chat feature не включалась.
- Пароль — вход команды (`accountPassword`), никогда не появляется в событиях; приватный
  материал не пересекает bridge (`hasLocalMaterial` вместо ключей).
- `/flora-fscp-e2e` не требовался (wire не тронут); `/apps-web-grid-placement` не требовался (UI нет).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2809 passed, 0 failed, 7 ignored** (+18) |
| `cargo test -p flora-client-ffi` | **32** (ABI 4 + boundary/queue 18 + async 10) |
| `cargo test -p flora-client-native` | 10 (6 unit + 4 transport) + 9 facade fixtures |
| `cargo test -p flora-client-bridge-contracts` | 13 |
| `cargo test -p flora-contracts-schema` | ok |
| `cargo run -p flora-contracts-schema -- check` | 11 схем well-formed; bridge green приняты, red отклонены |
| `cargo run -p flora-contracts-schema -- generate --check` | 19 артефактов совпадают |
| `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| `python tools/architecture_docs.py --check` | 79 existing + 0 planned; 29 decisions in sync |
| `node tools/check_path_names.mjs` | ok (2963 paths; baseline 0) |
| `node tools/doc_lint.mjs` | 137 files, 0 broken links, 0 numeric/cross-doc violations |
| `cargo deny check` | advisories/bans/licenses/sources ok |

Не прогонялись (не затронуто): wasm32 `chat` clippy, `npm run ci`/typecheck (TS не менялся),
`bridge_e2e`/`hydration_e2e` (маршрутов и UI нет), Android/iOS cross-build (нет NDK/Xcode на
хосте) — residual W9a host.

### Residual

- **Kotlin/Swift generated DTO и host glue** (Expo native module / JNI / Swift поверх C ABI):
  `transport.request` → HTTP → `transport.response`, keystore, handshake на живом хосте —
  следующий срез W9a; codegen сегодня только Rust.
- **Cross-build:** `cargo build -p flora-client-ffi --target aarch64-linux-android` /
  `--target aarch64-apple-ios`, Gradle/Xcode — требуют NDK/Xcode/macOS; на Windows невыполнимы.
- **Material lifecycle commands** (`fscp` load/persist/has/clear, logout wipe): FFI-поверхность
  пока только resolve/syncOnLogin/checkEpoch; `session.sign_out` отменяет in-flight, но не стирает
  локальный профиль — команда wipe и связка с logout — следующий срез.
- **Async transport latency** на `mobile-ref`, ASan/TSan-прогон C ABI, `native-bridge-allowlist`
  job — host/budgets (`budgets.md` — bridge/FFI).
- **Bridge DTO codegen для Kotlin/Swift**, `bridge-background` schema — следующие срезы.
- **`chat` feature surface** — W9c2; push/deep-link — P7-2; store packaging — W9d.
  **P7-1a не закрыт; P6-3a entry не объявлен; изменения волны не закоммичены.**

## Slice P7-1a (fourth) — local material lifecycle — 2026-11-26

- **Вход:** HEAD `866bb58` (`p7-1a`, third slice); рабочее дерево содержит незакоммиченные
  FCS2-доки (`FCS2-0`/`FCS2-1`/`G0`) — они не тронуты. `P-FCS2` не исполнялся (директива
  пользователя: вести P7 в обход FCS до готовности его спеки и плана). Production cutover/G2/P4/
  P5/P6 exit не объявлялись; FSCP wire/эпохи/backup/franking/группы/БД не менялись;
  `apps/*`/route table/nginx/CSP/i18n не менялись; chat feature не включалась; Kotlin/Swift glue
  и cross-build не появлялись; adjacency не менялась.
- **Модель:** runtime — `opencode/go/deepseek-v4.1-flash` (in-thread).
- `P7-1a | W9a local material lifecycle (fourth) | opencode/go/deepseek-v4.1-flash (in-thread) |
  done (agent part; host glue, cross-build, on-disk state store — residual) | гейты ниже |
  bridge schema v3 (27 $defs, 44 fixtures); 3 async commands; fscp.material; sign_out wipe`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Bridge schema | `x-bridge-version: 3`: `FscpMaterialRequest` (owner query), `FscpMaterialEventDto` (token-free status), `SessionSignOutRequest` (optional wipe payload); 6 фикстур (3 green + 3 red). v1–v2 определения, номера и layouts не менялись. |
| Generator | `flora-contracts-schema`: инвентарь bridge 14→17 объектов, 15→16 счётчиков, `x-bridge-version` 3; accept/reject-фикстуры; generated Rust перегенерирован (`generate --check` 19 артефактов). |
| Contracts crate | `flora-client-bridge-contracts`: `BRIDGE_SCHEMA_VERSION = 3` (ABI остаётся 1); реэкспорт 3 DTO; 2 новых теста (material surface, sign-out payload). |
| FFI ABI | событие 9 (`fscp.material`), команды 9–11 (`fscp.materialStatus`, `fscp.clearMaterial`, `fscp.wipeMaterial`), `event_kind::COUNT = 9`; C header и layout-тест обновлены. |
| FFI runtime | `fscp.materialStatus`/`fscp.clearMaterial` — async команды (§2); `fscp.wipeMaterial` — без payload; `session.sign_out` принимает опциональный `SessionSignOutRequest`: отмена in-flight → wipe заданного/всех профилей на worker-е → `session.state` + generation → completion после стирания; пустой payload — прежнее поведение. |
| FFI async engine | `AsyncJob::{MaterialStatus, ClearMaterial, WipeMaterial}`; `JobOutcome::{Material, Done}`; событие `fscp.material` строится только из `NativeProfileSummary` + `has_local_material`; при пустом профиле owner нормализуется через `normalize_owner` (реэкспорт native). |
| Tests | FFI 32 → 38 (status пустого/заполненного store, clear/wipe, sign-out wipe ack, sign-out wipe при in-flight resolve, legacy sign-out, аргументные отказы); bridge contracts 13 → 15. |

### Архитектурное решение

- **D-P7-1a-8 — материальный слой без ключей на bridge.** `load`/`persist` сырого материала
  в FFI не добавляются: это положило бы приватные ключи на UI-контракт (`ffi_abi.md` §6). Вместо
  них — `materialStatus` (существование, server device id, `hasDevicePair`, нормализованный owner)
  и явные `clear`/`wipe`; регистрация/восстановление по-прежнему пишут профиль внутри фасада.
- **D-P7-1a-9 — стирание на worker-е, ack после стирания.** Facade принадлежит worker-потоку,
  поэтому lifecycle-команды асинхронны; `session.sign_out` с wipe не может завершиться до
  стирания — иначе ОС может убить процесс между ack и erase. In-flight отменяется до постановки
  wipe в очередь, поэтому ранее запущенный resolve не воскресит материал после стирания
  (worker сериален, отмена проверяется до и после job).
- **D-P7-1a-10 — ABI остаётся 1.** Новые события/команды additive; сигнатура `ffi_command` и
  layout не менялись, `BRIDGE_SCHEMA_VERSION = 3` версионирует только payload-контракт.

### Границы

- Новых крейтов нет (**79**); `tools/architecture.toml`/adjacency не менялись; FFI видит ядро
  только через `flora-client-native`.
- FSCP wire/эпохи/backup/franking/группы и векторы не менялись; `products/fscp/ts`/
  `apps/web/lib/fscp` не тронуты; i18n не менялся; `apps/*`, route table, nginx, CSP не менялись.
- Пароль остаётся входом resolve/sync и в событиях не появляется; `fscp.material` не содержит
  приватного материала.
- `/flora-fscp-e2e` не требовался (wire не тронут); `/apps-web-grid-placement` не требовался
  (UI нет).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | **2817 passed, 0 failed, 7 ignored** (+8) |
| `cargo test -p flora-client-ffi` | **38** (ABI 4 + boundary/queue 18 + async 10 + material 6) |
| `cargo test -p flora-client-bridge-contracts` | 15 |
| `cargo run -p flora-contracts-schema -- check` | 11 схем well-formed; bridge green приняты, red отклонены |
| `cargo run -p flora-contracts-schema -- generate --check` | 19 артефактов совпадают |
| `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| `python tools/architecture_docs.py --check` | 79 existing + 0 planned; 29 decisions in sync |
| `node tools/check_path_names.mjs` | ok (2976 paths; baseline 0) |
| `node tools/doc_lint.mjs` | 141 files, 0 broken links, 32 legacy FIRA allowlisted, 0 numeric/cross-doc violations |
| `cargo deny check` | advisories/bans/licenses/sources ok (duplicate-crate warnings pre-existing) |

Не прогонялись (не затронуто): wasm32 `chat` clippy, `npm run ci`/typecheck (TS не менялся),
`bridge_e2e`/`hydration_e2e` (маршрутов и UI нет), Android/iOS cross-build (нет NDK/Xcode на
хосте) — residual W9a host.

### Residual

- **Kotlin/Swift generated DTO и host glue** (Expo native module / JNI / Swift поверх C ABI):
  `transport.request` → HTTP → `transport.response`, keystore, handshake на живом хосте —
  следующий срез W9a; codegen сегодня только Rust.
- **Cross-build:** `cargo build -p flora-client-ffi --target aarch64-linux-android` /
  `--target aarch64-apple-ios`, Gradle/Xcode — требуют NDK/Xcode/macOS; на Windows невыполнимы.
- **Native on-disk state store:** `KeyStorage`/token seam сейчас in-process; файловый/secure-store
  адаптер и `legacy_state_migration` §3 fixtures — host glue.
- **`chat` feature surface** — W9c2; push/deep-link — P7-2; store packaging — W9d.
  **P7-1a не закрыт; P6-3a entry не объявлен; изменения волны не закоммичены.**

## Slice P7-1a (fifth) — Expo native glue — 2026-11-30

- **Вход:** HEAD `41d8d404` (`arch`, `fcs2-5a`); рабочее дерево содержит только правки среза
  (`apps/mobile/package.json` — одна строка зависимости; новые каталоги
  `apps/mobile/modules/flora_client_ffi/` и `apps/mobile/scripts/`; этот файл). Production
  cutover/G2/P4/P5/P6 exit не объявлялись; FSCP wire/эпохи/backup/franking/группы/БД не менялись;
  `apps/web`/`apps/gov`/route table/nginx/CSP/i18n не менялись; chat feature не включалась;
  Rust-крейты, bridge schema, FFI ABI (`FFI_ABI_VERSION = 1`, события 1–9, команды 1–11) и
  `include/flora_client_ffi.h` не менялись; adjacency и `tools/architecture.toml` не менялись.
- **Модель:** runtime — Zed/Go `deepseek-v4.1-flash` (in-thread).
- `P7-1a | W9a Expo native glue (fifth) | deepseek-v4.1-flash (in-thread) | done (agent part;
  Gradle/Xcode-компиляция, cross-build и device parity — user-run в конце плана) | гейты ниже |
  Expo-модуль flora_client_ffi (Kotlin JNI + Swift), типизированная TS-обёртка, 2 cross-build
  скрипта, 19 JS-тестов обёртки`

### Что сделано

| Часть | Изменение |
| --- | --- |
| Модуль | `apps/mobile/modules/flora_client_ffi/` — `expo-module.config.json` (Android-модуль `expo.modules.floraclientffi.FloraClientFfiModule`, iOS `FloraClientFfiModule`), `package.json`, `flora_client_ffi.podspec`, `vitest.config.ts`, собственный `.gitignore`. |
| Android Kotlin | `FloraClientFfiNative` (`System.loadLibrary("flora_client_ffi")` + JNI-шим, `external fun flora_ffi_abi_version/subscribe/unsubscribe/poll_events/command/cancel`), `FloraClientFfiFrames` (разбор конверта: 24-байтовый заголовок + UTF-8 JSON), `FloraClientFfiPoller` (фоновый поток: wake-callback + страховочный тик 250 мс, рост буфера по `FFI_BUFFER_TOO_SMALL`, `stop()` — unsubscribe первым), `FloraClientFfiModule` (`isAvailable`/`abiVersion`/`subscribe`/`unsubscribe`/`pollEvents`/`command`/`cancel`, событие `onFfiEvent`). |
| JNI-шим | `android/src/main/cpp/flora_client_ffi_jni.c` + `CMakeLists.txt`: `RegisterNatives` пинит Kotlin-имена к ABI verbatim, символы `libflora_client_ffi.so` резолвятся `dlopen`/`dlsym` (модуль собирается до cross-build и деградирует в `isAvailable() === false`, а не в ошибку линковки), единственный wake-трамплин под мьютексом (release контекста не пересекается с колбэком). |
| iOS Swift | `ios/FloraClientFfiModule.swift` (та же поверхность через C-заголовок; `Function("command")` передаёт уже сериализованный JSON как UTF-8), `ios/FloraClientFfiPoller.swift` (`NSCondition` + поток, `passRetained` на время подписки, порядок lock'ов wakeLock → condition), `ios/FloraClientFfiFrames.swift` (явное little-endian чтение: ABI пишет native-endian, все Apple-таргеты little-endian), `ios/FloraClientFfiBridge.h` (bridging header), podspec вендорит `ios/FloraClientFfi.xcframework` и `ios/include/**/*.h`. |
| TS-обёртка | `src/bridge.ts` (без импорта Expo: `FFI_STATUS`/`EVENT_KIND`/`COMMAND_KIND`, DTO-типы с именами `flora-client-bridge-contracts` — `BridgeHandshake` в snake_case, остальные camelCase; `createFloraClientFfiBridge` — `abiVersion`/`subscribe`/`unsubscribe`/`pollEvents`/`command`/`cancel`/`handshake`/`setTransportHandler`/`onEvent`; request id монотонный и без переиспользования), `src/index.ts` (`requireOptionalNativeModule("FloraClientFfi")`, готовая обёртка + недоступная обёртка с внятной ошибкой). Токенов/ключей в типах нет. |
| Transport seam | `transport.request` парсится в `BridgeTransportRequestDto`, вызывается JS-хендлер хоста, ответ уходит командой `transport.response`; форма ответа нормализуется (ok ⇒ status 100..599, network/timeout/protocol ⇒ null/status), без хендлера — сразу `timeout` вместо 30-секундного ожидания ядра. URL/креденшелов в команде нет (`ffi_abi.md` §2.1). |
| Скрипты | `apps/mobile/scripts/build_flora_client_ffi_android.ps1` (rust targets + `cargo ndk … build -p flora-client-ffi --release`, копии в `jniLibs/<abi>/`, падает с инструкцией при отсутствии NDK/`cargo-ndk`/target), `build_flora_client_ffi_ios.sh` (device + simulator + `lipo` + `xcodebuild -create-xcframework`, падает без Xcode/cargo), `README.md` с точными командами пользователя. |
| Wire-up | `apps/mobile/package.json`: `"flora-client-ffi": "file:./modules/flora_client_ffi"`. Metro/`app.config.ts` не менялись: модуль подхватывается Expo autolinking после `npm install`, нативных плагинов/разрешений он не требует. |
| Harness | `src/bridge.test.ts` + `modules/flora_client_ffi/vitest.config.ts` — 19 тестов на фейковом нативном модуле (маски, коды, сериализация payload, handshake, cancel, валидация кадров, отказ подписки, seam happy/throw/timeout/bad-status, `dispose`). |

### Архитектурное решение

- **D-P7-1a-11 — JNI-шим, а не `RegisterNatives` из Rust.** Kotlin не умеет принимать C-указатели
  на функции, а Rust-ядро экспортирует только `flora_ffi_*`. Шим держит имена Kotlin-методов
  равными ABI (требование среза), резолвит символы лениво: библиотека собирается до cross-build,
  а отсутствие `.so` даёт `isAvailable() === false`. Внешних зависимостей нет: только NDK
  sysroot, pthread и dlopen.
- **D-P7-1a-12 — reader один.** `ffi_poll_events` — единственный читатель (`ffi_abi.md` §1),
  поэтому фоновый поток нативный, с wake-callback (только будит) и страховочным тиком; `pollEvents`
  в JS — ручной дренаж для тестов и тулинга, а `subscribe` идемпотентен в рамках сессии.
- **D-P7-1a-13 — seam отвечает обёртка.** JS-рантайм однопоточный, поэтому `transport.request`
  приходит событием, обёртка зовёт хендлер хоста и отвечает `transport.response`; ответ
  нормализуется до допустимой формы, иначе ядро отклонит его само. Хост владеет origin, путём,
  авторизацией и таймаутом — в команде только `transportId`/`operation`/`subject`/`body`.
- **D-P7-1a-14 — граница остаётся token-free.** TS-типы повторяют bridge DTO, ни одного поля
  токена/ключа/cookie; `payload` остаётся JSON-текстом, чтобы обёртка не подменяла контракт
  сериализацией. `accountPassword` — ввод пользователя для resolve/sync, не хранимый секрет.
- **D-P7-1a-15 — request id.** Монотонный счётчик без переиспользования: ядро реплеит
  завершённый `request_id` (окно 4096), поэтому wrap-around воскресил бы старое завершение;
  граница — `Number.MAX_SAFE_INTEGER` (контракт держит все счётчики JS-safe).

### Границы

- Новых крейтов нет (**79**); Rust-код, bridge schema, C header и adjacency не менялись.
- `apps/mobile/lib/**`, экраны, `app.config.ts`, `metro.config.js`, `apps/web`, `apps/gov`, i18n,
  FSCP wire/эпохи/backup/franking/группы и БД не тронуты.
- Корневой `.gitignore` игнорирует `**/ios/`; исходники iOS переоткрыты собственным
  `.gitignore` модуля (`!ios/`, `!ios/**`), а `FloraClientFfi.xcframework`, скопированный
  `ios/include/flora_client_ffi.h` и `android/src/main/jniLibs/` остаются игнорируемыми как
  артефакты cross-build.
- `/flora-fscp-e2e` не требовался (wire не тронут); `/apps-web-grid-placement` не требовался
  (UI нет); `/apps-web-messages-chat` не требовался (чата нет).

### Проверки

| Команда | Результат |
| --- | --- |
| `cargo test -p flora-client-ffi` | **38 passed**, 0 failed (ABI 4 + boundary/queue 18 + async 10 + material 6) |
| `cargo test -p flora-client-native --test fscp_facade` | **9 passed** (parity-фикстуры фасада) |
| `cargo fmt --all --check` | ok |
| `CARGO_INCREMENTAL=0 cargo clippy -p flora-client-ffi -p flora-client-native --all-targets -- -D warnings` | ok |
| `node tools/check_path_names.mjs` | ok (3182 paths; baseline 0) |
| `node tools/doc_lint.mjs` | 146 markdown files, 0 broken links, 32 legacy FIRA allowlisted, 0 numeric TTL, 0 cross-doc violations |
| `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| `npx tsc --noEmit` (apps/mobile) | ok |
| `npx vitest run --config modules/flora_client_ffi/vitest.config.ts` | **19 passed** |
| `npx eslint modules/flora_client_ffi` | ok |
| NDK clang `-fsyntax-only -Wall -Wextra -Werror` на JNI-шиме (aarch64/armv7/x86_64 android24) | ok |
| `bash -n apps/mobile/scripts/build_flora_client_ffi_ios.sh`; `pwsh Get-Command -Syntax …android.ps1` | ok (синтаксис) |

Не прогонялись (вне хоста/по правилу среза): Gradle/Kotlin-компиляция модуля и Swift/Xcode-
компиляция; `cargo build --target aarch64-linux-android|aarch64-apple-ios`; device/эмулятор
прогон `bridge.handshake` → `transport.request` → `transport.response`. Это **user-run шаг в
конце плана**, дата не назначается.

### Residual

- **Cross-build и device parity — user-run в конце плана:** `build_flora_client_ffi_android.ps1`
  + `npx expo run:android` (и `build_flora_client_ffi_ios.sh` + `expo run:ios` на macOS). Ни
  Gradle, ни Xcode, ни эмулятор в этом срезе не запускались; Kotlin/Swift-код не компилировался.
- **`npm install`** нужен, чтобы `file:`-зависимость появилась в `node_modules` (обновляет
  lockfile — вне write zone среза).
- **Native on-disk state store** (`KeyStorage`/token seam), `legacy_state_migration` §3 —
  по-прежнему host glue; приложение живёт на in-process store.
- **Latency/ASan** `mobile-ref` и C ABI (`budgets.md`), `native-bridge-allowlist` job — host/budgets.
- **Kotlin/Swift codegen bridge DTO** — сегодня TS-типы повторяют `flora-client-bridge-contracts`
  вручную (codegen только Rust); `bridge-background` schema — следующий срез.
- **Один reader на процесс:** `subscribe` идемпотентен, вторая подписка без `unsubscribe`
  возвращает текущий id; отдельные параллельные подписки с разными масками не поддержаны
  (ABI допускает до 8, glue — одну).
- **`chat` feature surface** — W9c2; push/deep-link — P7-2; store packaging — W9d.
  **P7-1a не закрыт; P6-3a entry не объявлен; изменения волны не закоммичены.**
