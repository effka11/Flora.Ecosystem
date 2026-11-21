# Client state envelope — формат, ключи и ротация

**Статус:** target-normative (rev 20; [`ADR-16`](../adr/ADR-16-target-v14-stage1-product.md)); формальная W0a-приёмка — item 20/23, именные подписи pending. До приёмки документ — target, не current. Карта — [`next-architecture.md`](../../next-architecture.md) §8.3; реализация — `flora-client-state` + `flora-client` / `flora-client-fscp-state` / `flora-client-chat`.

**Назначение:** задать один формат локального зашифрованного состояния клиента и **полный протокол ротации ключа**, чтобы nonce/rotation не оставались prose-буллетом. Спецификация не меняет FSCP wire и не описывает серверные backup-форматы (`documents/security/e2e-security.md`).

## 1. Scope

| Входит | Не входит |
| --- | --- |
| `ClientStateEnvelope` — локальный storage: session meta, FSCP session, key backup, chat cache | FSCP wire, RKE, epoch rotation |
| Локальная иерархия ключей storage: KEK→DEK | Серверный key backup (`UserE2EKeyBackup`) |
| `ClientStateKeyMeta`, nonce, AAD, revision, key rotation | Пароль/recovery-фраза и их KDF |
| Crash/two-tab/cross-profile инварианты | UI-политика unlock |

## 2. Envelope

```text
ClientStateEnvelope {
  version: u16,
  kind: StateKind,
  revision: u64,
  key_id: KeyId,
  aead: Aead,            // aes256-gcm | xchacha20-poly1305
  nonce: Nonce,          // 12 bytes для AES-GCM; 24 bytes для XChaCha20
  ciphertext: Vec<u8>,
}
```

- `version` — версия формата envelope; additive-only в пределах major; неизвестная более новая версия — fail closed без перезаписи.
- `kind` — namespaced `StateKind` (`<domain>.<name>`); доменные крейты владеют своими kind-константами: `fscp.profile`, `fscp.session`, `fscp.keyBackup`, `chat.cache`, `session.meta`. `flora-client-state` проверяет формат/namespace и уникальность, но не содержит доменного allow-list. Registry `kind → owner` — `tools/architecture.toml` (`state_kinds`) + CI uniqueness/owner; новый `kind` — registry entry + migration + запись в этой спеке. Владельцы: `flora-client-fscp-state` — `fscp.profile`/`fscp.session`/`fscp.keyBackup`; `flora-client` — `session.meta`; `flora-client-chat` — `chat.cache`.
- `revision` — монотонный per `kind`; lower/equal revision отклоняется; запись с более высоким revision побеждает.
- `key_id` — идентификатор DEK (не FSCP epoch и не `backupKeyId`). DEK оборачивается KEK; envelope шифруется DEK. **DEK — один на `kind`:** keyring хранит отдельную `ClientStateKeyMeta` на каждый `kind`; `writes`/`write_limit`/`state`/rotation — per kind; KEK общий.
- `aead` — выбранный AEAD; фиксирует длину nonce и лимит записей. Смена AEAD — через миграцию/ротацию, не in-place.
- `nonce` — CSPRNG на каждую запись; AES-GCM — 12 байт, XChaCha20-Poly1305 — 24 байта; хранится рядом с ciphertext; не переиспользуется.
- `ciphertext` — AEAD-шифртекст payload.

Envelope header (`version`, `kind`, `revision`, `key_id`, `aead`, `nonce`) — **не секрет**, но целостность header защищается AAD.

## 3. Key meta

```text
ClientStateKeyMeta {
  meta_version: u16,
  kind: StateKind,       // keyring entry owner
  account_id: String,    // account binding
  profile_id: String,    // origin/storage namespace binding
  key_id: KeyId,         // DEK id
  kek_id: KeyId,         // KEK id
  mac_key_id: KeyId,     // MAC key id (profile MAC key)
  wrapped_dek: Vec<u8>,  // DEK, зашифрованный KEK
  wrap_nonce: Nonce,     // nonce обёртки
  wrap_aead: Aead,       // AEAD обёртки
  created_at: u64,
  writes: u64,
  write_limit: u64,
  state: active | rotating | retiring | retired,
  old_key_id: Option<KeyId>,
  new_key_id: Option<KeyId>,
  rotation_txn_id: Option<u64>,
  committed: bool,
  mac: Mac,              // HMAC-SHA256(profile_mac_key, canonical meta)
}
```

- `writes` инкрементируется **до** записи ciphertext; запись при `writes >= write_limit` запрещена. Порядок: increment → recompute `mac` → write meta → write envelope; crash между шагами восстанавливается по `revision`/`mac`.
- Persistence policy: envelope write — на committed transition/message boundary, не на каждый внутренний FSM step; `fscp-client` effects помечают persist-point; bounded coalescing queue; `revision` остаётся монотонным; per-kind write rate limit.
- `write_limit` — политика per-platform:
  - AES-GCM: nonce 12 байт; hard limit `2^32`; operational rotate threshold `2^31`.
  - XChaCha20-Poly1305: nonce 24 байт; hard limit `2^64`; operational rotate threshold `2^48`.
- `state` — единственный источник истины для ротации **своего `kind`**; `rotation_txn_id` — монотонный id транзакции; `committed` — маркер завершения. Keyring хранит набор meta (по одной на `kind`); глобальная KEK одна, DEK у каждого kind свой. Keyring index (`kind -> key_id`) — не секрет, хранится рядом с meta; при старте читается целиком; дубликат/неизвестный kind — fail closed.
- **`meta_version`:** добавление `account_id`/`profile_id` — новый `meta_version`; meta без них (shadow/legacy) не является production meta и не читается production path; `W2c2` создаёт production meta с новым `meta_version`. **`mac` аутентифицирует meta:** `profile_mac_key` — non-extractable HMAC-ключ профиля (отдельный или derived via HKDF из profile root key; не тот же AES-GCM key напрямую); canonical meta — length-prefixed поля без `mac`; `mac_key_id`, `account_id` и `profile_id` входят в canonical meta. Невалидная `mac` — fail closed, без чтения/записи envelope; tamper — security event. `meta_version` входит в MAC. **Rotation:** KEK rotation пере-подписывает (re-MAC) meta всех kind; смена `mac_key_id` — re-MAC всех kind; DEK rotation — re-MAC только своего kind. `ClientStateKeyMeta` не является секретом, но её целостность обязательна.
- **KEK→DEK:** `kek_id` идентифицирует KEK профиля; `wrapped_dek` — DEK, зашифрованный KEK; `wrap_nonce`/`wrap_aead` фиксируют обёртку. KEK — non-extractable на web (WebCrypto) или OS keystore на native. `ClientStateKeyMeta` хранит `kek_id`, `mac_key_id`, `wrapped_dek`, `wrap_nonce`, `wrap_aead`; смена KEK переупаковывает `wrapped_dek` и пере-подписывает meta; envelope-данные не перешифровываются. На web transient extractable unwrap DEK допускается только внутри rotation Worker (§5.2); активный DEK остаётся non-extractable.
- **Wrap AEAD/nonce:** `wrap_aead` — AES-KW (nonce не используется; `wrap_nonce` пустой) или AES-GCM (12-byte CSPRNG nonce, unique per KEK, never reused); wrap limit for AES-GCM ≤ 2^31 per KEK, then KEK rotation; rewrap on KEK rotation uses fresh nonce; wrap failure — fail closed, no envelope write.

## 4. AEAD, AAD, nonce

- AEAD: AES-256-GCM (WebCrypto, non-extractable `CryptoKey`, nonce 12 байт) или XChaCha20-Poly1305 (native adapter, nonce 24 байта). Выбор фиксируется per-platform, кодируется в `aead` и не меняется без миграции. `AES-256-GCM` на web — **единственное at-rest исключение** ([`ADR-21`](../adr/ADR-21-crypto-suite-pq-migration.md)); wire, media и backup v2 — `XChaCha20-Poly1305`; native — `XChaCha20-Poly1305`.
- **`Aead`/`Mac` traits:** envelope-операции выполняет адаптер, реализующий `Aead` (seal/open) и `Mac` (sign/verify); web-адаптер использует WebCrypto с non-extractable `CryptoKey`, native — RustCrypto. `flora-client-state` владеет форматом/AAD/rotation state machine и не получает raw key bytes; raw-key export в web-сборке запрещён и проверяется CI.
- AAD — length-prefixed конкатенация:

```text
len(version) || version ||
len(kind) || kind ||
len(aead) || aead ||
revision (u64 BE) ||
len(key_id) || key_id ||
len(account_id) || account_id ||
len(profile_id) || profile_id
```

- `len(x)` — `u32` big-endian число байт (implementation note, `P3-3a`: rev 20 не фиксировал ширину; одна ширина держит web/native фикстуры идентичными). `revision` — без префикса, фиксированные 8 байт; `version` — `u16` BE, т.е. `len(version) = 2`.

- `account_id` и `profile_id` — аккаунт + Social/Gov/messaging namespace; **в envelope не хранятся**, передаются в decrypt из storage namespace; cross-account и cross-profile swap обязаны отклоняться. `profile_id` — per origin, не per implementation: `social.web.v1` для Stage 2A и Stage 2B same-origin; `social.shell.v1` — только отдельный shell origin.
- `kind` — namespaced `StateKind`; namespace (`session`, `fscp`, `chat`) входит в AAD как строка; доменный allow-list — у потребителя, не у `flora-client-state`.
- `aead` входит в AAD: смена `aead` без ключа/повторного шифрования отклоняется.
- Nonce: CSPRNG; AES-GCM — 12 байт, XChaCha20 — 24 байта; для AES-GCM уникален на ключ; при достижении `write_limit` запись запрещена до ротации.
- Nonce не выводится из `revision`, `kind` или `key_id`; повтор nonce — security event и fail closed.

## 5. Ротация ключа

### 5.1. Триггеры

1. `writes >= write_limit` (плановый порог).
2. Ручной trigger security owner (инцидент/подозрение на компрометацию).
3. Смена `profile_id`/namespace (новая область — новый ключ).
4. Обновление платформенного AEAD (новый ключ; старый — только N−1 read).

### 5.2. Транзакция

1. Взять Web Lock `flora-state-writer` (Web) или единственный writer-лок (native).
2. Прочитать `ClientStateKeyMeta` целевого `kind`; если `state == rotating` — продолжить с шага 4.
3. Создать новый DEK `key_id`; записать meta `state=rotating`, `old_key_id`, `new_key_id`, `wrapped_dek`, `mac_key_id`, `mac`, `rotation_txn_id=next`, `committed=false`.
4. Пере-шифровать envelope-записи **только затронутого `kind`** новым DEK, `revision = revision + 1`; каждая запись — отдельная атомарная запись. Ротация KEK переупаковывает `wrapped_dek` всех DEK и re-MAC-ит meta всех kind, данные не перешифровываются. **Web KEK rotation:** `wrapped_dek` — ciphertext; dedicated Worker выполняет transient `unwrapKey` DEK с `extractable: true` только на время rewrap, `wrapKey` под новый KEK, затем transient handle удаляется, а Worker завершается; **«zeroize» для WebCrypto не заявляется** (GC/handle не гарантируют стирание); активный DEK для envelope-операций остаётся non-extractable. Окно transient-extractable и residual risk фиксируются в threat model §5.2; альтернатива — DEK rotation + re-encrypt envelope (для KEK rotation не применяется) либо re-encrypt при неприемлемом риске.
5. Записать meta `committed=true`, `state=active`, `new_key_id`, обновлённый `mac` (и `mac_key_id` при KEK rotation); старый DEK — `retiring`.
6. Держать `retiring` ключ для чтения N−1 до истечения TTL (W0a фиксирует; ориентир — 24 h или один релиз); затем `retired` и удалить. Удаление затрагивает только meta этого `kind`; остальные kind продолжают работать на своих DEK.
7. Снять лок.

### 5.3. Crash recovery

- Crash **до** `committed=true`: meta `rotating`; старый ключ остаётся валидным для чтения; при старте ротация повторяется с шага 4.
- Crash **после** `committed=true`, но до очистки: meta `active` с новым ключом; старый ключ `retiring`; cleanup повторяется.
- Torn write: запись с неполным envelope отклоняется; используется предыдущая валидная запись; security event.
- Rollback ключа запрещён: нельзя вернуть `retired` ключ в `active`.

### 5.4. Two tabs

- Вторая вкладка не пишет: ждёт лок или читает последнюю валидную версию.
- Если `ClientStateKeyMeta.rotation_txn_id`/`committed` изменился — вкладка перечитывает meta и envelope, а не перезаписывает.
- `BroadcastChannel`/storage event — только уведомление; источник истины — meta + envelope.

## 6. Rollback и миграция

- Schema rollback — N−1: `version` envelope читается, более новая — recovery-prompt, не молчаливый fail.
- **State rollback:** `revision` отклоняет stale write только против текущей meta; восстановление старой валидной пары envelope+meta не детектируется без trusted monotonic anchor. Native — counter в OS keystore/secure store; web — anchor отсутствует, residual risk документирован. FSCP session restore без server epoch/sequence check запрещён; при mismatch — re-unlock + key-backup restore, не молчаливый reset. Endpoint check (server DTO — `flora-messaging-contracts` (owner); generated copy — `flora-client-api-contracts`; server validation — `fscp-core` over primitives (`last_epoch`/`last_sequence`), `flora-messaging` maps DTO → primitives; epoch store — `flora-messaging`; маршрут: клиент → shell `/api/fscp/epoch-check` (auth/CSRF/rate-limit; bff/shell route table) → `flora-api` internal route, напрямую в браузер не публикуется) принимает `last_epoch`/`last_sequence` и возвращает current/mismatch; без endpoint web-путь — re-unlock.
- **Legacy import:** exact TS keys/records → `StateKind`/`FscpState`, conversion, idempotency and fixtures — [`legacy-state-migration.md`](legacy-state-migration.md); документ создаётся до `W2c1a`. Если `W2c1a` уже импортировал legacy state, flag-rollback на TS после первого production envelope-write запрещён; shadow discard/rollback разрешён; rollback — re-unlock + key-backup restore. **Production write gate:** `W2c1a` import — shadow в `<origin>.shadow.v1` + отдельный `StateStore`; production envelope write и wipe legacy — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; production import — `W2c2` после gate.
- Key rollback не вводится: `retired` ключ не восстанавливается.
- `MigrationRegistry` применяет schema-миграции **после** успешной ротации; миграция и ротация не смешиваются в одной транзакции.
- `ClientCacheSnapshot` — отдельный не-секретный артефакт; в envelope не входит. Unknown newer/older snapshot version — ignore snapshot + client fetch; рендер без schema check запрещён.

## 7. Тесты и гейты

- Nonce uniqueness на 1M записей/ключ (fixture + property), отдельно для 12- и 24-байтного nonce.
- **Production write gate:** `W2c1a` shadow import в `<origin>.shadow.v1`; ни одной production envelope-записи до `W2c2` keyring/meta MAC + `FscpEpochCheck`; legacy sources не wipe до этого gate; production import — `W2c2`; shadow data удаляется/не читается production path.
- **Production write gate (restore):** verified end-to-end restore drill (fresh key-backup + session/chat cache recovery) и documented read-only export/downgrade decision; без этого production envelope write не включается. **Backup cadence/RPO:** W0a фиксирует cadence и RPO; last-backup timestamp; restore drill покрывает stale/offline backup; production write gate включает RPO-решение.
- `aead`/nonce length round-trip (12/24); cross-platform fixture AES-GCM ↔ XChaCha20.
- **Key-meta integrity:** tamper `writes`/`write_limit`/`state`/`rotation_txn_id`/`committed`/`mac_key_id`/`account_id`/`profile_id`/`mac` → fail closed; **cross-account/cross-profile meta swap — fail closed**; meta round-trip; meta 1M writes boundary; **keyring per kind: rotate one kind, read/retire other kinds without re-encryption; KEK rotation re-wraps all DEKs and re-MACs all metas; `mac_key_id` rotation re-MACs all kinds**.
- **StateKind:** namespace/format validation; доменный kind не проходит через чужой namespace; unknown kind — fail closed/recovery; **registry `tools/architecture.toml` uniqueness/owner проверяется CI; keyring entry без `kind`/дубликат `kind` — fail closed; `envelope.kind != meta.kind` — fail closed**.
- Rotation boundary: `writes == write_limit - 1`, `== write_limit`, после ротации.
- Crash before/after `committed=true`; torn write; повторный старт.
- Two tabs: writer/reader, stale meta, concurrent rotation.
- Cross-profile **и cross-account** envelope swap rejection; `account_id` mismatch — fail closed.
- Restore старой валидной пары envelope+meta: native — counter mismatch fail closed; web — documented residual risk; FSCP session — server epoch/sequence check или re-unlock.
- Legacy import: exact mapping/fixtures — [`legacy-state-migration.md`](legacy-state-migration.md); TS state → envelope по `fscp.profile`/`fscp.session`/`fscp.keyBackup`; `chat.cache` — discard/rebuild; `session.meta` (tokens) — discard/re-auth; no flag-rollback after first production envelope write; shadow discard/rollback allowed; cross-account/profile swap.
- Wrapped-DEK tamper и KEK rotation без перешифровки данных.
- **Web KEK rotation:** transient extractable DEK handle только внутри rotation Worker; handle dropped и Worker terminated до снятия lock; **no zeroize claim** для WebCrypto; активный DEK остаётся non-extractable; residual risk документирован.
- N−1 schema read; unknown newer version — recovery-prompt.
- Redaction/zeroize: passphrase/ключи/plaintext не в логах; ключ в zeroize-обёртке.
- `cargo test -p flora-client-api-contracts -p flora-client-state -p flora-client` + web/native adapter fixtures; CI `client-state` job.

## 8. Non-goals

- Не заменяет FSCP epoch/ratchet/key backup rotation.
- Не задаёт серверный backup и recovery.
- Не вводит plaintext-fallback при недоступном WebCrypto/IDB — fail closed.
- Не владеет доменным реестром `kind`: namespace/формат проверяет state-крейт, набор kind — доменные крейты.
