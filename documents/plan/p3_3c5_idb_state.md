# P3-3c-5 — IndexedDB state store и shadow-import driver

**Статус:** рабочий дизайн (не нормативный); исполнение — `P3-3c-5`. Нормативная база: [`client_state_envelope.md`](../security/client_state_envelope.md) §2/§4/§5.4, [`legacy_state_migration.md`](../security/legacy_state_migration.md) §1–§3, [`next_architecture.md`](../../next_architecture.md) §8.1/§8.3.

**Зачем документ:** реализация `IdbStateStore` + wasm-фасада + TS-драйвера — механика поверх уже принятых крейтов. Здесь зафиксированы решения, которые иначе пришлось бы принимать по ходу (схема БД, ключи, имена lock/флага/маркера), чтобы их можно было отревьюить до кода.

## 1. Что уже готово (не переделывать)

| Слой | Крейт/модуль | Состояние |
| --- | --- | --- |
| Формат envelope, AAD, revision | `flora-client-state` (`envelope.rs`) | принят, golden-тест AAD |
| Порт AEAD + seal/open | `flora-client-state` (`aead.rs`) | принят, async RPITIT |
| Порт `StateStore` | `flora-client-state` (`store.rs`) | принят |
| WebCrypto AES-GCM адаптер | `flora_client_web/src/web/state.rs` | принят, подтверждён в браузере |
| Планировщик миграции + JSON-граница | `flora_client_fscp_state/src/import.rs` | принят (`plan_shadow_import_json`, `plan_to_json`) |
| Применение плана | `flora_client_fscp_state/src/shadow.rs` | принят (`apply_shadow_import`, `ShadowImportApplied::to_json`) |

Не хватает ровно трёх вещей: IndexedDB-реализации `StateStore`, wasm-фасада, TS-драйвера.

## 2. Схема IndexedDB

```text
DB:    flora-client-state        version: 1
store: envelopes   key = `${profileId}\u0000${kind}`   value = JSON envelope (ClientStateEnvelope)
store: keys        key = `${profileId}\u0000${kind}\u0000${keyId}`  value = CryptoKey (non-extractable, structured clone)
```

- `profileId` — **часть первичного ключа**: shadow (`social.web.shadow.v1`) и production (`social.web.v1`) живут в одной БД, но не видят друг друга; production path не читает shadow-namespace (`legacy_state_migration.md` §2.2).
- Разделитель `\u0000` — потому что `profileId`/`kind` содержат точки и двоеточия; NUL в них невозможен.
- `CryptoKey` кладётся значением (structured clone сохраняет `extractable: false`); никакой raw-export и никакого base64-ключа в БД.
- `onupgradeneeded` создаёт оба store (`create_object_store("envelopes")`, `create_object_store("keys")`); upgrade-путь только additive (новый store — версия +1, существующие данные не трогаются).
- `IdbStateStore` реализует `flora_client_state::StateStore`:
  - `read(kind)` → get по `${profileId}\0${kind}` → `Option<ClientStateEnvelope>` (нет записи — `None`, не ошибка);
  - `write(envelope)` → **в одной транзакции** read-current + `accept_write` + put (правило §2 конверта применяет адаптер);
  - `remove(kind)` → delete; отсутствие — не ошибка;
  - `Error` — enum с `Envelope(EnvelopeError)` (для `From`) + `Platform` (IDB/JS).
- Один JS-хелпер `request_to_promise` (onsuccess/onerror через общий `Rc<RefCell<Option<Result>>>` + `Waker`) — единственная неочевидная часть; `IdbOpenDbRequest` дополнительно несёт `onupgradeneeded`.

`web-sys` features (добавить к списку в `flora_client_web/Cargo.toml`): `IdbFactory`, `IdbDatabase`, `IdbTransaction`, `IdbTransactionMode`, `IdbObjectStore`, `IdbRequest`, `IdbOpenDbRequest`, `DomStringList`, `Event`, `EventTarget` (если ещё нет).

**Addendum P3-4b (2026-11-21, реализовано).** Схема выросла до `version: 2` — **additive** store `keyMeta`
(`key = ${profileId}\u0000${kind}`, value = JSON `ClientStateKeyMeta`). `onupgradeneeded` создаёт только
отсутствующие store (`objectStoreNames.contains`), поэтому version-1 база сохраняет `envelopes`/`keys`.
Общий IDB-слой — `flora_client_web/src/web/state_db.rs` (`STATE_DB_VERSION`, `STATE_DB_STORES`,
`open_state_db`, `wait`); TS-зеркало в `apps/web/lib/fscp/shadow_import.ts` открывает ту же версию.

- `IdbKeyMetaStore` — `KeyMetaStore`: `read`/`write` по `${profileId}\0${kind}`, `remove` для probe/cleanup.
- `WebCryptoKek` — `KekAdapter` с AES-256-GCM wrap (KEK non-extractable, usages `wrapKey`/`unwrapKey`).
  `AES-KW` отклоняется: у него нет `additionalData`, т.е. wrap AAD (`wrap.rs`) нечем bind-ить.
  `generate_dek` выдаёт **транзиентно** extractable DEK (требование `wrapKey`), активный handle
  получается `unwrapKey(..., extractable = false)` и только он ходит в envelope-операции.
- `WebCryptoMac` — `MacAdapter` на HMAC-SHA-256 (non-extractable, `sign`/`verify`).
- Фасады: `stateKeyringSelfCheck` (meta round-trip, MAC, tamper, cross-account/profile, rotation,
  two-tabs — всё в браузере, без выдачи ключей) и `dryRunProductionImport` (production namespace,
  запись структурно недостижима: `dry_run_production_import` принимает `&S`).

## 3. wasm-фасад

```text
applyShadowImport(planJson: string, accountId: string, profileId: string) -> Promise<string>
```

- Вход — выход `plan_shadow_import_json` (driver не пересобирает план вручную).
- Внутри: `IdbStateStore::open(profileId)` + `WebCryptoAead` + DEK из `keys` (get; если нет — `generate_aes_gcm_key` + put) + `apply_shadow_import(..., nonces = crypto.getRandomValues)`.
- Выход — `ShadowImportApplied::to_json()` (JSON-строка): `{written:[kind], alreadyImported:[kind]}`.
- Ошибки — `Err(JsValue)` с сообщением; **никаких** ключей/plaintext в тексте ошибки.
- Профиль: только `fscp` (`#[cfg(feature = "fscp")]`), рядом с `stateAeadSelfCheck`; в production entry (P4) исключается export-allowlist-ом.
- Один DEK на все kind-ы (минимальный writer); per-kind DEK — P3-4 keyring (`key_id` уже в заголовке).

## 4. TS-драйвер (`apps/web/lib/fscp/shadow_import.ts`)

Порядок (всё под Web Lock, идемпотентно):

1. Guard: флаг `NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT === "1"`; иначе — no-op (TS-fallback остаётся SoT).
2. `navigator.locks.request("flora-fscp-import", …)` — отдельный lock, **не** `flora-auth-refresh` (`legacy_state_migration.md` §2.2).
3. Маркер `flora.fscp.legacyImport.v1.<account_id>`: если `status === "done"` — выход (идемпотентность; источник истины всё равно envelope-revision).
4. Собрать источники:
   - owner tag `flora.fscp.ownerUserUuid` → `legacyOwner`;
   - профиль в порядке `sealed vault (IDB flora-fscp-vault/profiles, AAD = ownerNorm)` → `flora.fscp.profile.v1.<ownerNorm>` → flat (`agreementPrivateB64`/`signingPrivateB64`/`deviceUuidFromServer`);
   - `keyBackup`: существующий путь `getKeyBackup` + `decryptKeyBackup` (пароль уже в памяти после unlock); KDF/AEAD-сбой → **не** писать `fscp.keyBackup` (фикстура `key-backup-kdf-failed`).
5. `accountId = userUuid.trim().toLowerCase()` из server session (не из LS).
6. `planShadowImportJson({ accountId, profileId, legacyOwner, profile, keyBackup })` → план.
7. `applyShadowImport(planJson, accountId, profileId)`.
8. Маркер `{ status: done|partial|failed, migrationId, kinds, date }` (без ключей). Legacy **не** wipe-ится: cleanup — только production readback в `W2c2`.

Фикстуры — `legacy_state_migration.md` §3; маппинг на шаги:

| Fixture | Шаги проверки |
| --- | --- |
| `healthy-vault` / `sealed-vault` | vault → profile, LS пуст, shadow записан |
| `legacy-flat` | flat keys → profile |
| `legacy-flat-foreign-owner` | `ForeignOwner`, 0 записей |
| `malformed-profile` / `unknown-newer` | fail closed, источник не перезаписан |
| `key-backup-kdf-failed` / `key-backup-malformed` | `fscp.keyBackup` не пишется |
| `torn-write` | обрыв после profile → повторный прогон дописывает остальное (`alreadyImported` не пуст) |
| `two-tabs` | второй таб ждёт lock → `alreadyImported` по всем |
| `cross-account-swap` / `cross-profile-swap` | AEAD reject |
| `shadow-discard` | удалить namespace `social.web.shadow.v1` — production/legacy целы |
| `chat-cache-plaintext` | `chat.cache` не пишется вообще |

## 5. Порядок исполнения

1. `web-sys` features + `IdbStateStore` + host-тест невозможен (IndexedDB) → smoke только в браузере.
2. wasm-фасад + сборка `--features fscp` + Playwright-harness (как в P3-3c-2).
3. TS-драйвер + маркер + lock + флаг.
4. Browser-прогон фикстур §4 (сценарий: seed IDB/localStorage → вызвать драйвер → прочитать БД в браузере).
5. Запись в `## Execution log`; production write остаётся выключенным (P3-G).

## 6. Границы

- Не менять формат envelope/AAD/revision и `apply_shadow_import` — они приняты.
- Не вводить per-kind DEK, MAC/meta и rotation — это P3-4.
- Не включать production namespace, не wipe-ить legacy, не читать shadow из production path.
- Canary-пороги и подписи — FSCP owner + security owner (human).
