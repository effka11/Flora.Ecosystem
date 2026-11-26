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
