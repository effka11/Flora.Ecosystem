# Legacy state migration — TS FSCP storage → `ClientStateEnvelope`

**Статус:** historical for v1 import; `ClientStateEnvelope` mechanics remain relevant for v2 state. **2026-11-26:** v1 FSCP retired by [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md); legacy v1 FSCP sources are **not imported** — они discard с data-loss acceptance ([`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3). Hard gate `W2c1a` относится к historical v1-миграции и не является target `P-FCS2`. **Владелец:** FSCP owner + Flora.Client lead. **Со-подписант:** security owner.

**Нормативная база:** [`client_state_envelope.md`](client_state_envelope.md) §2/§6/§7, [`next_architecture.md`](../../next_architecture.md) §8.2/§8.3, [`ADR-20`](../adr/adr_20_pre_execution_closure.md) §5, [`w0a_decision_record.md`](../plan/w0a_decision_record.md) items 17/20/23.

**Инварианты:**

1. Молчаливый reset запрещён. Нечитаемый/неизвестный источник → re-unlock + key-backup restore, не перезапись.
2. Plaintext-секреты не попадают в логи, telemetry, fixtures и `ClientCacheSnapshot`.
3. Импорт one-time и idempotent; повторный запуск не меняет уже записанные `kind`.
4. После первого **production** envelope-write flag-rollback на TS запрещён (TS не увидит новые `revision`/epoch). Production write — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; до этого import — shadow, legacy sources не wipe.
5. Импорт никогда не смешивает аккаунты: owner mismatch → источник остаётся нетронутым для своего владельца.
6. **Old TS + new Rust coexistence:** в `W2c1a` старый TS-tab принудительно reload/feature-disable до первой **production** envelope write; shadow import не является legacy writer; параллельный production legacy writer запрещён; fixture `old-ts-tab+new-rust-tab`; canary abort on decrypt failure cluster.

## 1. Source inventory

Проверено по коду на 2026-11-12. Значения ключей — идентификаторы; секретные значения в документе не приводятся.

### 1.1. localStorage (web origin `social.*`)

| Ключ | Формат | Секрет | Судьба |
| --- | --- | --- | --- |
| `flora.fscp.profile.v1.<ownerNorm>` | JSON `FscpProfileRecord` (`agreementPrivateB64`, `signingPrivateB64`, `deviceUuidFromServer`) | да | → `fscp.profile`; после readback wipe |
| `flora.fscp.agreementPrivateB64` | base64 string (legacy flat) | да | → `fscp.profile` (fallback, только при совпадении owner); wipe |
| `flora.fscp.signingPrivateB64` | base64 string (legacy flat) | да | то же |
| `flora.fscp.deviceUuidFromServer` | string (legacy flat) | нет | то же; `null` при пустой строке |
| `flora.fscp.ownerUserUuid` | string (owner tag) | нет | owner guard; wipe после import |
| `flora_chatOrganizer:v1:<userUuidNorm>` | JSON `ChatListOverlayState` (FSCP-ORG decrypted cache) | **да (plaintext cache)** | **discard/rebuild** в `chat.cache`; wipe |
| `flora_session_v1` | JSON `CanonicalRecord` (`version:1`, `kind:"active"`/`"empty"`, `revision`, `session`, `legacyMirror`) | да (tokens) | **discard**; `session.meta` не импортируется; re-auth |
| `flora_access_token`, `flora_refresh_token`, `flora_expires_at` | string (legacy triplet) | да (tokens) | **discard**; re-auth |
| `flora_pending_profile_setup` | string/JSON | нет | **discard**; UI state, не домен |
| `flora.storage.version` | number (MigrationRegistry) | нет | новый registry key; legacy значение не переносится |

`ownerNorm` = `ownerUserUuid.trim().toLowerCase()` — фактическое правило текущего кода (`apps/web/lib/fscp/keys.ts`, `storage.ts`).

### 1.2. IndexedDB — sealed vault

| База / store | Ключ | Значение | Судьба |
| --- | --- | --- | --- |
| `flora-fscp-vault` v1 / `meta` | `wrapKey` | non-extractable AES-GCM `CryptoKey` | **не переносится**; остаётся как rollback source (non-chat — до `W2c1b-security`, chat — до `W2c1b-chat`), затем wipe |
| `flora-fscp-vault` v1 / `profiles` | `ownerNorm` | `SealedProfileBlob { v:1, iv:12B, ct }`, AAD = UTF-8 `ownerNorm` | → `fscp.profile` (decrypt тем же wrap key в процессе import); после readback — остаётся как rollback source до `W2c1b-security` (chat — до `W2c1b-chat`) |

Vault — SEC-1 at-rest слой; профиль там — точная копия `FscpProfileRecord`, поэтому `fscp.profile` импортируется из vault первым источником, LS — fallback (порядок как в `getProfile`).

### 1.3. Server — key backup

| Объект | Формат | Секрет | Судьба |
| --- | --- | --- | --- |
| `KeyBackupPayloadOut` | `version:1`, `backupRevision`, `backupKeyId`, `userUuid`, `primaryKeyEpochId`, `epochSetRevision`, `epochSetHashBase64Url`, `kdf` (argon2id), `aead` (xchacha20-poly1305 + nonce), `ciphertextBase64Url` | ciphertext | metadata + decrypt → `fscp.keyBackup`; ciphertext остаётся server SoT |
| `KeyBackupPlaintext` | `primaryKeyEpochId`, `keyEpochs: KeyEpochBackupEntry[]` | да | → `fscp.keyBackup` / `fscp.session` после unlock |
| `KeyEpochBackupEntry` | `keyEpochId`, `status: active/locked/recovered/retired`, `rootKeyBase64Url`, `epochAccountIdentityPrivateKeyBase64Url`, `epochAccountIdentityPublicKeyBase64Url`, `conversationKeyBackups[]` | да | `fscp.keyBackup` |
| `ConversationKeyBackup` | `conversationUuid`, `conversationKeyBase64Url`, `ratchetStateBase64Url` | да | `fscp.session` (opaque legacy blob) |

**Факт кода:** web-клиент не хранит ratchet state локально; единственный источник per-conversation состояния — server key backup, расшифровываемый при unlock (`products/fscp/ts/src/key_backup.ts`, `apps/web/lib/fscp/key_backup.ts`). Поэтому `fscp.session` при первом импорте создаётся из расшифрованного backup, а не из localStorage.

## 2. Mapping old → new

| New `kind` | Payload (envelope plaintext) | Источник | Правило |
| --- | --- | --- | --- |
| `fscp.profile` | `FscpProfileRecord` + `deviceUuidFromServer?` | sealed vault → LS profile → legacy flat | первый непустой источник; owner guard; `fscp.profile` — один на `account_id` |
| `fscp.session` | `LegacySessionMigration { migration_id, backupRevision, epochSetRevision, conversations: [{ conversationUuid, conversationKeyBase64Url, ratchetStateBase64Url, status }] }` | `KeyBackupPlaintext.conversations` | opaque legacy blob; lazy upgrade в `FscpState` при первом использовании conversation; поля не переинтерпретируются |
| `fscp.keyBackup` | `LegacyKeyBackupMigration { migration_id, backupRevision, backupKeyId, primaryKeyEpochId, epochSetRevision, epochSetHashBase64Url, kdf, keyEpochs[] }` | `KeyBackupPayloadOut` + `KeyBackupPlaintext` | ciphertext не дублируется в envelope; хранится metadata + epoch set |
| `chat.cache` | — | `flora_chatOrganizer:v1:*` | **discard**; rebuild из FSCP-ORG wire; plaintext cache не импортируется |
| `session.meta` | — | `flora_session_v1` / legacy triplet | **discard**; auth tokens никогда не в envelope; re-auth |

### 2.1. `account_id` / `profile_id`

AAD строится по [`client_state_envelope.md`](client_state_envelope.md) §4.

| Поле | Значение | Вывод |
| --- | --- | --- |
| `account_id` | `userUuid.trim().toLowerCase()` | совпадает с текущим `ownerNorm`; источник — server session (`userUuid`), не localStorage owner tag |
| `profile_id` | `social.web.v1` (Social web, Stage 2A и Stage 2B same-origin), `social.web.shadow.v1` (W2c1a shadow import), `social.shell.v1` (только отдельный shell origin), `gov.web.v1` (apps/gov), `messaging.<host>.v1` (messaging origin) | стабильная строка **на origin**, не на реализацию; same-origin cutover не меняет `profile_id`; не содержит user data |

Legacy `ownerUserUuid` используется только как guard: импорт выполняется, если `trim().toLowerCase()` совпадает с `account_id`. Orphan flat keys без owner tag — discard (текущее поведение `readLegacyFlatProfile`).

### 2.2. Revision и idempotency

- Первый импорт пишет `revision = 1` на каждый `kind`.
- Payload содержит `migration_id = uuidv5(account_id | source_kind | source_hash)`; повторный импорт с тем же `migration_id` — no-op.
- Если `kind` уже существует с `revision ≥ 1`: импорт не перезаписывает; при `migration_id` mismatch — запись в security log и fail closed (чужой источник).
- Non-secret import marker `flora.fscp.legacyImport.v1.<account_id>` хранит `{ status: done|failed|partial, migration_id, kinds[], date }`; маркер не содержит ключей и может быть удалён — импорт остаётся идемпотентным за счёт envelope `revision`/`migration_id`.
- Импорт выполняется до первого FSCP-использования в `W2c1a`; параллельные вкладки — через Web Locks (`flora-auth-refresh` не используется; отдельный lock `flora-fscp-import`).
- **Shadow vs production:** `W2c1a` shadow import пишет в `profile_id = <origin>.shadow.v1` (Social web — `social.web.shadow.v1`) и отдельный `StateStore`; production `kind`/`revision` не трогаются; legacy sources не wipe. Production import — `W2c2` после keyring/meta MAC + `FscpEpochCheck`; только тогда production envelope write и legacy wipe.

### 2.3. Cleanup

| Источник | Когда удаляется |
| --- | --- |
| legacy flat keys | после успешного **production** readback `fscp.profile` (W2c2); shadow import не wipe-ит legacy |
| `flora.fscp.profile.v1.*` | после успешного **production** readback (W2c2); shadow import не wipe-ит legacy |
| sealed vault `profiles`/`meta` | non-chat rollback source — до `W2c1b-security`; chat — до `W2c1b-chat` (sealed vault wipe — после canary exit) |
| `flora_chatOrganizer:v1:*` | **deferred to P6-2:** production import `W2c2` для non-chat не wipe-ит organizer cache (`flora_chatOrganizer:v1:*` остаётся, TS `/messages` воссоздаёт его); cleanup + chat-kinds discard/no-import — P6-2 (shadow-namespace cleanup; messaging origin re-bootstraps) |
| `flora_session_v1` + triplet | не импортируются; очищаются существующим logout/`Clear-Site-Data` |

**Rev 21.3 errata (2026-11-15), синхронизировано P0-D7:** «cleanup» разведён по фазам — organizer cache остаётся до P6-2 (`W2c2` non-chat import его не wipe-ит; TS `/messages` воссоздаёт кэш); chat-kinds на P6-2 — discard/no-import + shadow-namespace cleanup, messaging origin re-bootstraps.

### 2.4. Messaging origin (W7b2a bootstrap)

Messaging origin — отдельный storage namespace (`profile_id = messaging.<host>.v1`), поэтому legacy `localStorage`/sealed vault shell-origin туда не копируются. Bootstrap:

1. Origin генерирует собственные device keys (`fscp.profile`) и регистрирует device в текущей key epoch.
2. Active-устройство той же epoch (shell-origin device в переходный период) подписывает `device-approve`; E2E root/conversation material передаются в device-recovery envelope на новый device public key — server-mediated/encrypted, не через `postMessage`.
3. Если active-устройства нет — независимый unlock + key-backup restore (новая epoch), затем import `fscp.keyBackup`/`fscp.session` из server backup.
4. После approve/write shell-origin chat keys wipe-ятся; `/messages` редиректит на messaging origin; dual-origin chat запрещён.

Fixtures: `messaging-first-visit`, `messaging-approve-happy`, `messaging-approve-denied`, `messaging-no-active-device` (re-unlock + key-backup), `messaging-double-bootstrap` (idempotent).

## 3. Fixtures

Обязательный набор; fixtures генерируются из кода, не руками.

| Fixture | Содержимое | Ожидание |
| --- | --- | --- |
| `healthy-vault` | sealed vault + LS profile отсутствует | `social.web.shadow.v1` `fscp.profile` создан; production/vault не тронуты до `W2c1b-security`/`W2c1b-chat` |
| `legacy-flat` | только 4 flat keys + owner tag | shadow `fscp.profile` создан; flat keys остаются до production W2c2 |
| `legacy-flat-foreign-owner` | owner tag ≠ `account_id` | import не выполняется; источник не тронут |
| `sealed-vault` | vault blob с корректным AAD | shadow profile импортирован; production envelope не тронут |
| `malformed-profile` | JSON без `agreementPrivateB64`/`signingPrivateB64`, битый base64 | fail closed; re-unlock; источник не перезаписан |
| `unknown-newer` | envelope `version` > supported | fail closed без перезаписи; recovery prompt |
| `key-backup-kdf-failed` | неверный пароль/повреждённый KDF | `fscp.keyBackup` не пишется; UI — re-unlock; ciphertext не тронут |
| `key-backup-malformed` | `primaryKeyEpochId`/`epochSetHash` mismatch | fail closed; не писать частичный `fscp.keyBackup` |
| `cross-account-swap` | envelope создан для другого `account_id` | decrypt reject; import abort |
| `cross-profile-swap` | envelope создан для другого `profile_id` | decrypt reject; import abort |
| `torn-write` | crash между shadow `fscp.profile` и `fscp.session` | restart: shadow import продолжается по `migration_id`; production не тронут |
| `two-tabs` | две вкладки одновременно | один writer по Web Locks; второй — no-op |
| `old-ts-tab+new-rust-tab` | старый TS пишет legacy, новый Rust — envelope | старый tab forced reload/feature-disable; новый client rejects legacy write; divergence отсутствует |
| `chat-cache-plaintext` | `flora_chatOrganizer:v1:*` | discard at production import/cache rebuild; shadow не пишет `chat.cache`; plaintext больше не пишется |
| `shadow-namespace` | `W2c1a` shadow import | `social.web.shadow.v1`; production `kind`/`revision` не тронуты; legacy целы |
| `shadow-discard` | abort после shadow import | shadow удалён; production state отсутствует; legacy целы |
| `production-import-after-gate` | `W2c2` после keyring/meta MAC + `FscpEpochCheck` | production envelope создан; legacy wipe; shadow не читается production path |
| `session-tokens` | canonical/triplet | discard; re-auth; токены в envelope отсутствуют |

## 4. Rollback / abort matrix

| Точка | Состояние | Разрешённое действие |
| --- | --- | --- |
| До shadow import | legacy sources целы | flag-rollback на TS разрешён (signed release/config) |
| Shadow import (`W2c1a`) | production envelope не тронут; legacy целы | discard shadow; flag-rollback разрешён; production import не начинался |
| Shadow partial (`W2c1a`) | частичный shadow import; production не тронут | продолжить shadow import (idempotent) или discard shadow; flag-rollback разрешён |
| Production partial (после `W2c2` gate) | частичный production import | продолжить import (idempotent), либо abort → re-unlock + key-backup restore; flag-rollback запрещён |
| После всех kind, canary | envelope SoT | rollback — только re-unlock + key-backup restore; TS-fallback не пишет в те же `kind` |
| Production write (после `W2c2` gate) | envelope SoT | flag-rollback запрещён; только re-unlock + key-backup restore |
| Old TS tab пишет legacy после envelope SoT | envelope SoT | flag-rollback запрещён; forced reload/feature-disable; test `old-ts-tab+new-rust-tab` |
| `W2c1b-security` + release | TS-крипто удалено (non-chat); chat TS — `W2c1b-chat` | emergency — Rust-only hotfix + feature-disable; TS-крипто не восстанавливается |
| Нечитаемый `kind`/источник | fail closed | re-unlock + key-backup restore; молчаливый reset запрещён |

Rollback-триггеры: decrypt failure rate, revision mismatch, cross-account reject, import partial > 1 release. Пороги — `transition.md` §13 canary; решение фиксирует FSCP owner + security owner.

## 5. W2c1a exit criteria

- Все fixtures зелёные на web-адаптере (`IndexedDB` + `WebCrypto`) и native-адаптере (файл/secure store).
- Round-trip: legacy → envelope → unlock → FSCP session restore совпадает по `conversationUuid`/`ratchetStateBase64Url`.
- Повторный запуск import — no-op; `revision` не растёт.
- Legacy plaintext keys отсутствуют после production readback (W2c2); shadow readback не wipe-ит legacy; `ClientCacheSnapshot` не содержит секретов (redaction test).
- Rollback N−1 schema read; unknown newer — recovery prompt.
- **Production write gate:** `W2c1a` shadow import (`<origin>.shadow.v1`) не пишет production envelope и не wipe-ит legacy до `W2c2` keyring/meta MAC + `FscpEpochCheck`; production import — `W2c2` после gate.
- Документ обновлён при изменении реальных ключей/структур; CI `client-state` + `fscp-legacy-import` jobs зелёные.

## 6. Подпись

**Статус:** unsigned; W0a item 20/23; W0b blocked until signed.

| Роль | Имя | Дата | Подпись |
| --- | --- | --- | --- |
| FSCP owner | | | |
| Flora.Client lead | | | |
| Security owner | | | |
