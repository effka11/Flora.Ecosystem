# FFI ABI — `flora-client-ffi` (Mobile)

**Статус:** target-normative (rev 21.2). Зависит от accepted [`ADR-22`](../adr/ADR-22-platform-ui-substrates.md) и [`ADR-20`](../adr/ADR-20-pre-execution-closure.md). Карта — [`next-architecture.md`](../../next-architecture.md) §8.1; bridge DTO SoT — `artifacts/contracts/bridge`; владелец — `flora-client-ffi`.

**Назначение:** зафиксировать event/command ABI, backpressure, доставку и resync для native UI. ABI версионируется независимо от версии крейта; breaking — новый номер; host держит N/N−1.

## 1. Event ABI

```c
uint32_t ffi_abi_version(void);

SubscriptionId ffi_subscribe(uint32_t kind_mask, FfiCallback callback, void *user_data);
int32_t ffi_unsubscribe(SubscriptionId id);

int32_t ffi_poll_events(uint8_t *buffer, size_t capacity, size_t *out_written);
```

- Callback — wake-only: не дренирует очередь и не несёт payload. Payload доставляется только через `ffi_poll_events`.
- `ffi_poll_events` — единственный reader; FIFO per kind; `BufferTooSmall` возвращает required length и не теряет события.
- Completion/reject — обычные события, коррелируются по `request_id`.
- Envelope: `#[repr(C)] { version: u32, kind: u32, generation: u64, payload_version: u32, payload_len: u32 }` + UTF-8 JSON.
- Layout-тест `size_of`/`align_of` в Rust и C header; payload ≤64 KiB; per-kind `payload_version`; unknown `kind` игнорируется.
- `user_data` принадлежит вызывающему и валиден до `ffi_unsubscribe`.
- Callback — на выделенном Rust-потоке, без внутреннего lock, без реентерабельности.
- `catch_unwind` на каждой `extern "C"` границе или `panic=abort`; unwind через FFI запрещён.
- `ffi_poll_events` проверяет null/overflow/alignment; возвращает `BufferTooSmall` + required length.
- Rust 2024: `#[unsafe(no_mangle)]`, `unsafe extern "C"`, `unsafe_op_in_unsafe_fn = "deny"`.

## 2. Command ABI

```c
int32_t ffi_command(uint32_t kind, uint64_t request_id, const uint8_t *payload, size_t len);
int32_t ffi_cancel(uint64_t request_id);
```

- Completion/reject приходят событием `{ request_id, status, payload_version, payload }`.
- `request_id` уникален на процесс; команда не блокирует UI-поток; duplicate `request_id` идемпотентен.
- Null/overflow/alignment и переполнение очереди — явные коды.
- Команды и события используют один `FFI_ABI` на крейт.

## 3. Доставка и backpressure

Каждый kind классифицируется:

- **Critical** — session/auth/state/chat state/key lifecycle: state не теряется; event может быть coalesced в `state.snapshot`; при заполнении очереди producer применяет bounded backpressure, не вечный block.
- **Droppable** — progress/telemetry/non-critical UI hints: drop-политика `latest`/`oldest` per kind, drop counters.

Требования:

- Bounded queue; max subscriptions, размер очереди на kind и порядок доставки фиксируются.
- Drop counters доступны через event/metric.
- Critical kinds not droppable means not lost: critical state фиксируется в core state/durable queue; event может быть coalesced в `state.snapshot` с `generation`. Producer не блокирует UI-поток бесконечно: bounded wait/backpressure timeout; on timeout/overflow UI requests snapshot after resume. Silent loss запрещён; blocking UI thread запрещён.

## 4. Snapshot/resync

При overflow, рестарте UI или расхождении `generation` UI обязан запросить snapshot:

- Команда `state.snapshot` (kind mask) с `request_id`.
- Completion event `state.snapshot` содержит `generation` и полный state для запрошенных kind.
- UI заменяет локальное состояние snapshot'ом и продолжает с текущего `generation`.
- Snapshot не заменяет FSCP state; `FscpState` восстанавливается через `flora-client-fscp-state` и server epoch check.
- Kotlin/Swift не опрашивают состояние напрямую; snapshot — command/event.

## 5. Тесты

- `FFI_ABI`/bridge schema + smoke/layout; size/align C header.
- Null/overflow/alignment; `BufferTooSmall` capacity boundaries.
- command/cancel/backpressure/duplicate `request_id`; non-blocking UI.
- overflow critical → backpressure, no loss; overflow droppable → drop counters.
- background/terminate/resume: critical state recoverable via snapshot; producer timeout; no UI-thread block.
- snapshot after overflow/restart; generation mismatch → resync.
- `catch_unwind`/`panic=abort`; unwind not across FFI.
- FFI call/event latency budget — [`budgets.md`](../perf/budgets.md).

## 6. Non-goals

- Не второй UI↔core contract; background — `bridge-background` schema под тем же transport.
- Не wasm UI.
- Не передаёт токены/ключи/raw state в UI.
