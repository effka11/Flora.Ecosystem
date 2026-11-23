# P3-1 transport plan — bootstrap/sync residuals and `flora-client` core

**Статус:** рабочий план (не нормативный). Owner: client lead. Depends: P2-S2 (done), `fscp-client` kernel policies (done).
**Назначение:** закрыть transport-residual P2-F2 (`bootstrap.test.ts` orchestration, `sync_on_login.test.ts`) в `flora-client` (Stage 2A) и не протащить I/O в I/O-free kernel.

> **Актуальное состояние (2026-11-21).** Разделы §1–§3 фиксируют исходный замысел; реализация разошлась с ним по трём пунктам, и это решение, а не долг:
>
> 1. FSCP-оркестрация живёт в отдельном крейте `flora-client-fscp`, а не в `flora-client`: нормативный §8.1 [`next_architecture.md`](../../next_architecture.md) запрещает FSCP-зависимость transport-ядра. `flora-client` остался I/O-free transport core (§1, строки про `bootstrap`/`syncOnLogin`/`keys` читать как «`flora-client-fscp`»).
> 2. Порт `Kdf` (§2) удалён: kernel `fscp_client::decrypt_key_backup` выводит Argon2id сам, потребителя у порта не было. KDF-worker — отдельное решение при wasm-бюджете старта (owner web + security).
> 3. `loadOrCreate` (§1, `keys.ts`) не портируется: в TS он `@deprecated`, замена — `resolve_fscp_material_on_device` (P3-2c-2b).
>
> Закрыто: `bootstrap`/`syncOnLogin`/`keys`/`keyBackup`/`resilience` — 110 тестов `flora-client-fscp`; transport core — 58 тестов `flora-client`; браузерный пайплайн и поверхность wasm-транспорта — `P3-1b-2a` (артефакт `apps/web/scripts/build_flora_client_wasm.ts`, коннектор `apps/web/lib/realtime_wasm.ts`, флаг `NEXT_PUBLIC_FLORA_REALTIME_WASM`, автофолбэк на legacy). Остаток P3-1 — `P3-1b-2b`: включение флага на живом стенде и browser-проверка реконнекта/resync (§4 rollback = снятие флага).

## 1. Что переносится из `products/fscp/ts`

| TS module | Что переносится | Куда |
| --- | --- | --- |
| `bootstrap.ts` | `resolveFscpMaterialOnDevice`, `ensureKeyBackupOnServer`, `retryPendingFscpOperation`, `publishAgreementPublicKey`, `syncFscpDeviceUuid`, `restoreFromPasswordBackup`, `finalizeWithServerPubkey`, `finalizeRestoredMaterial` | `flora-client` (новый крейт, P3-1) |
| `sync_on_login.ts` | `ensureKeyBackupOnServer` (revision/anti-clobber), `syncFscpOnLogin` | `flora-client` |
| `resilience.ts` | `withFscpRetry`, `FscpDeadline`, `classifyTransportFailure` | `flora-client` (transport half) |
| `keys.ts` | `load/persist/clear/loadOrCreate` (storage/upload) | `flora-client` + `KeyStorage` port |
| `key_storage.ts` | adapter trait | `flora-client` (implemented by `flora-client-fscp-state` / host) |
| `key_backup.ts` | `bootstrapPlaintextFromLocalMaterial`, `restoreLocalMaterialFromBackupPlaintext` | `flora-client` (uses kernel `key_backup` codecs) |
| `sodium.ts` / `kdf.ts` | Argon2id host adapter/fallback | `flora-client` (platform adapter) |

Остаётся в `fscp-client` (kernel, без I/O): `bootstrap_policy` (`account_requires_key_restore`, `can_decrypt/can_send`, `should_prefer_backup_over_local`), `local_material` (pure derive/self-check/record codec), `key_backup` codecs, `login_handoff`, `resilience::FscpBackupError` taxonomy.

## 2. Порты (traits) `flora-client`

| Port | Методы | Реализация |
| --- | --- | --- |
| `E2eApi` | `get_e2e_state`, `get_key_backup`, `put_my_e2e_public_key`, `put_key_backup`, `try_get_user_e2e_public_key` | HTTP adapter (Bearer / shell proxy) |
| `KeyStorage` | `get_profile`, `set_profile`, `clear_profile`, `clear_all_profiles` | `flora-client-fscp-state` / host (IndexedDB, MMKV, file) |
| `Clock` | `now_ms`, `now_utc` | host |
| `RetrySleeper` | `sleep(delay)`, deadline | host (tokio/browser timers) |
| `Kdf` | Argon2id derive (fallback-capable) | platform adapter (`fscp-crypto::pwhash` or worker) |
| `Telemetry` | `capture(kind, reason)` | host |

Правило: `flora-client` не импортирует `flora-auth`, `flora-content`, `flora-messaging` internals; только `*-contracts` и `fscp-client`.

## 3. Маппинг тестов

### `bootstrap.test.ts` (8 orchestration/resilience-кейсов)

| TS case | P3-1 target |
| --- | --- |
| 500 при чтении backup → `transient_error`, не `wrong_password` | `bootstrap::resolve` + `E2eApi` fake (500) + `resilience::classify` |
| transient read retry → `ready` на второй попытке | `RetrySleeper` fake + attempt counter |
| реальный AEAD fail → `wrong_password` | fake backup с испорченным AEAD + `FscpBackupError` |
| KDF failure → `transient_error` | `Kdf` fake returns error |
| сериализация concurrent passwordless/password resolves для одного owner | owner-scoped mutex (Web Locks / tokio) |
| дедупликация login-sync reads, Argon2id один раз | `ResolveReadSnapshot` + memoized reads |
| локальный материал сохраняется при исчерпании retry на чтении pubkey | fake `E2eApi` failure + storage assertion |
| hung read завершается по shared deadline | `FscpDeadline` + fake hung future |

### `sync_on_login.test.ts` (12 кейсов)

| TS case | P3-1 target |
| --- | --- |
| skip на `locked` / `freeze` | `sync::ensure_key_backup` guards |
| healthy backup → unchanged | no PUT |
| unreadable + authoritative → heal + revision bump | PUT once, revision+1 |
| unreadable + NOT authoritative → anti-clobber | no PUT |
| local pub ≠ server pub → refuse | no PUT |
| local self-check fail → refuse | no PUT |
| malformed never overwritten | no PUT |
| KDF failure during authoritative login → no overwrite | no PUT |
| publish missing pubkey then upload | PUT pubkey + backup |
| first backup missing + PUT 409 | conflict mapping |
| transient resolve failure → `transient_error` without throw | error mapping |
| known reads passed, backup derived once | memoized reads |
| read retry, `apiPutKeyBackup` exactly once | RetrySleeper + PUT counter |

## 4. Acceptance (DoD)

- `cargo test -p flora-client` зелёный; все 20 transport-кейсов портированы с mock-портами (никакой сети/ФС в тестах).
- `cargo test -p fscp-client` без изменений (kernel purity 0).
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`.
- `validate_architecture_rust.ps1` — `flora-client` adjacency: `fscp-client` + `*-contracts` only; no Social internals.
- Rollback-флаг/legacy путь для transport cutover (P3-1 requirement) с evidence ≤5 min.
- Security review: нет токенов в wasm; storage/PII redaction; retry не повторяет write (PUT) вслепую.

## 5. Порядок

1. Создать `flora-client` (P3-1) с портами и transport core.
2. Перенести `resilience` (retry/deadline/classify) + `keys` storage/upload + `keyBackup` bootstrap helpers.
3. Перенести `ensureKeyBackupOnServer` + `syncFscpOnLogin` и тесты.
4. Перенести `resolveFscpMaterialOnDevice` и тесты.
5. Gate P3-1; обновить `p2_f2_parity_review.md` residual registry (2 пункта → closed в P3-1).
