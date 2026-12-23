# FSCP v2 — FCS-2 normative specification

**Current status (2026-11-28, revision 21):** normative target; `FCS2-G0` **closed 2026-11-28** by the final independent FCS-2/security/architect panel review of revision 21 (M54–M56, M57–M58; 0 blockers / 0 majors; evidence [`execution_record.md`](../plan/execution_record.md)); code starts at `FCS2-2`; G1/G2 open. Revision 21 applies the security-panel closure in place: exact replay lookup by `(senderUserUuid, messageUuid)` runs before the active-device registry check and returns the stored result when the sender device is now `pending`/`revoked` or its epoch is no longer current (§7.5/§7.7), and stored exact replay is independent of the retained `bundleRevision` window — the 1800 s window governs only the first acceptance of a non-stored wire (§3.2/§7.13/§7.16a). Errata to D37/D42 plus D34 owner/date; no new decision and no new wire. The revision log below is historical.

**Amendment (2026-12-17, ADR-30):** mobile-first bootstrap via bridge v10 `fscp.v2.bootstrapEpoch` (passphrase/private halves/derived keys never cross bridge; sealed `POST .../epochs` via host transport operation `postEpochs`), auto-approve with fresh step-up consent (`auto-approve-consent`, TTL 300 s, `autoApproveDeviceUuids`), and silent first-contact TOFU anchor (rebind key-change warning retained). Wire bytes, existing HTTP DTO names and D-decision numbers do not change; only additive route/DTO field and bridge v10 command/operation; no wire migration.

**Amendment (2026-12-17, D72 — errata to D40):** password-backed v2 backup — the account password (user input) is the backup passphrase for new records; a device after password login restores the server key backup when new-device approval is off, password change re-seals the backup to the new password (`bridge v12` commands 26–28, event 23), and the opt-in Auth setting `requireNewDeviceApproval` (default off) gates new devices by trusted-device approval. Wire bytes and existing DTOs do not change; the random client-only passphrase of D40 remains only for legacy/bootstrap-without-password records.

**Amendment (2026-12-19, D74):** automatic device approval is disabled. `auto-approve-consent` always returns `403 messaging.e2e.devices.auto_approve_disabled`, `GET .../pending-devices.autoApproveDeviceUuids` is always `[]` (field retained for wire compatibility), and D2D recovery to a pending target always requires an explicit user fingerprint confirmation on a trusted source device. Trust is granted manually by email code from a trusted device; `user_trusted_devices_v2`/`user_trusted_reset_devices_v2` are checked strictly (no implicit trust without a primary epoch; first-device bootstrap is explicit at login). No wire bytes, DTO names or D-decision numbers change. **Temporary closure (2026-12-23):** the device-management and recovery settings UI/API (`me/devices*`, history/chat protection toggles, recovery phrase, `recovery-backup*`) are removed until the feature is reworked; `auto-approve-consent` stays disabled and the FSCP wire/crypto core is unchanged.

**Revision history (historical; current status above):** implementation — `P-FCS2` ([`implementation_plan.md`](../plan/implementation_plan.md) §10A). **Revision 18 (2026-11-27): closing review M19/M20/m12–m14 applied — §15 review status made historical (code blocked); D65 clarified: a single epoch > 2 MiB is indivisible and requires the recovery phrase, subsets (D64) apply only when every epoch ≤ 2 MiB but the full set exceeds one envelope; current gate cites revision 18.** **Revision 17 (2026-11-27, historical; superseded by revision 18): final review M16–M18/m8–m11 applied (D65–D66) — D2D per-epoch plaintext 2 MiB; prune only fully unused own sessions (`sendN == 0`, `recvN == 0`, empty `skipped`, no locally recorded sent messages), otherwise explicit user confirmation; G0 status cites revision 17.** **Revision 16 (2026-11-27): review M12–M15/m1–m7 applied (D62–D64) — bounded backup budget (session 96 KiB encoded, 256 sessions/epoch, epoch 4 MiB, plaintext 8 MiB, outer 12 MiB); lease request DTO; revoked/inactive recipient → stale set; D2D subset transfer completion; disclosure metadata wording.** **Revision 15 (2026-11-27): review B1–B3/M1–M11/m1–m5 applied (D53–D61) — account-identity keys in bundle trust fields and lease/recipient equality (B2/B3); limit basis, skipped cap 512, D2D envelope cap, franking disclosure tuple, device-bound pre-key data-loss, `recipients_incomplete` code.** **`FCS2-G0` re-opened 2026-11-27 (D53): revision 14 changed normative bytes after the r13 closure without an independent review; G0 closure is pending final independent review of revision 18, and code does not start at `FCS2-2` until then.** **Revision 14 (2026-11-27): R38–R45 (review M1–M8) applied — server registry record mandatory/no server-side TOFU (§7); franking receipt `serverSigningPublicKey` anchored to registry `serverKeyId` (§15); client-side ratchet-tuple dedupe (§5.3/§6.5); complete §16/D45 error list.** **Revision 6 (2026-11-27): findings B1–B5 и majors M5–M8 применены — replay pre-check до расхода OPK; retention consumed OPK/signed pre-key; KDF input/domain и AAD metadata для backup/recovery; v2 `unlock-complete` hybrid signature object; target-проверка source-подписи D2D; X25519 RFC 7748 rule; compromised fallback policy; exact bundle field names; client-side verify organizer/preview. Revision 7 (2026-11-27): R20–R27 decided/applied — D31 направленные сессии с `sessionId`, D32 initial epoch нового аккаунта, D33 один current recovery record, D34 SPK lifetime residual; R23–R26 exact-byte patches. Revision 8 (2026-11-27): S1–S7 applied — device-bundle preimage, `POST epochs` v2 field set, per-v2-epoch watermark, canonical Unicode, exact media block, self-copy count, `unlock-complete.v2` domain. Revision 9 (2026-11-27): review closure R28–R37 — D36 epoch binding/safety number, D37 replay/freshness, D38 identity key storage, D39 nullable `previewKey`; §7 order and error contract aligned; `FCS2-1e` applied.** `FCS2-G0` был закрыт 2026-11-27 (role-owner D47) после revision 13 + final independent re-review; closure was re-opened on 2026-11-27 by D53 (see revisions 15–18). Внешний аудит — гейт `FCS2-G2`, не отменяет нормативность байтов. **Revision 10 (2026-11-27):** D40–D48 applied — backup passphrase (account password/Auth hash never open backup), normal v2 epoch rotation §3.7, device `bundleRevision`/update endpoint, lease expiry/idempotency, backup merge/limits, `PUT key-backup` companion/primary, exact-byte pins, portable `KeyEpochPublicIdentity`; **Revision 11 (2026-11-27):** M16 initiator-ready, M17 manifest/`epochSetHash`, M22 fixed `chunkSize` applied. **Revision 12 (2026-11-27):** S8–S11 applied — lease returns published active bundle + lease descriptor; registry retains previous active bundle revisions for in-flight exact wire; `epochSetManifest` uses §10.1 commitment field names; `unlock-complete.v2` binds `epochSetRevision` and server checks outer `keyBackup` fields; `FCS2-G0` was not yet closed at revision 12. **Revision 13 (2026-11-27):** S12–S17 applied — client-side bundle revision/security-field equality, manifest plaintext coverage is client-side, `unlock-complete` binds `primaryKeyEpochId`, lease descriptor owner/expiry checks, cosmetic `epochSetRevision` bump reject; `FCS2-G0` was closed 2026-11-27 (role-owner D47) after final independent review; the closure was later re-opened (D53) and code start is blocked until the revision 18 review.

**Заменяет:** FSCP v1 (`fscp1:`) для новых сообщений. v1 retired решением [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md); v1-история и backup не читаются. Исторический архив — [`fscp_v1_historical.md`](fscp_v1_historical.md).

**Suite:** `FCS-2` — `X25519 + ML-KEM-768`, `Ed25519 + ML-DSA-65`, `XChaCha20-Poly1305`, `HKDF-SHA-256`, `Argon2id`, `SHA-256` wire transcript, `SHA-512` safety number, 24 слова recovery, `XChaCha20-Poly1305` STREAM media. Источник решения — [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md).

**Versioning:** `fscpProtocolVersion = 2`, `messageEnvelopeVersion = 2`, `cryptoSuite = "FCS-2"`. Неизвестный suite/версия — fail closed. Downgrade на v1 запрещён: v1-wire не парсится и не расшифровывается.

---

## 1. Область и модель

FCS-2 описывает:

- 1:1 DM между устройствами (`fscp2:`);
- групповой sender-key конверт (`fscpg2:`, до 128 участников);
- органайзер чатов (`fscporg2:`);
- notification preview (`fscpnp2:`);
- key backup/recovery v2;
- media v2 (STREAM);
- franking v2.

Сообщения шифруются на клиенте. Сервер хранит ciphertext, публичные ключи и метаданные доставки; он не расшифровывает историю, не получает root key, escrow или «ключ поддержки».

**Устройство и handshake — единица сессии.** Каждая пара `(ownDeviceUuid, peerDeviceUuid)` имеет одну или несколько ratchet-сессий, различаемых `sessionId`; одновременная инициация обеих сторон создаёт две направленные сессии, которые сосуществуют. Одно сообщение содержит по одной записи `recipients[]` на каждое активное устройство получателя и на каждое другое активное устройство отправителя в `keyEpochId` конверта (§3.3/§7.8; устройства `locked`/`retired` epoch не включаются); отправляющее устройство может включать себя, а в self-DM обязано (§6.3/§7.8).

**Epoch binding (D36).** `keyEpochId` конверта — собственная текущая primary epoch отправителя; epoch получателя определяется `recipientDeviceKeyId` и может отличаться. Общая session state хранит epoch инициатора и ответчика (§5.4); safety number связывает обе identity/epoch (§9).

---

## 2. Криптографические примитивы

| Назначение | Примитив | Параметры |
| --- | --- | --- |
| Key agreement (классика) | `X25519` | 32-byte keys |
| Key agreement (PQ) | `ML-KEM-768` (FIPS 203) | ek 1184 B, ct 1088 B, ss 32 B |
| KDF | `HKDF` RFC 5869, `SHA-256` | extract/expand |
| AEAD | `XChaCha20-Poly1305` IETF | key 32 B, nonce 24 B |
| Подпись (классика) | `Ed25519` | pk 32 B, sig 64 B |
| Подпись (PQ) | `ML-DSA-65` (FIPS 204) | pk 1952 B, sig 3309 B |
| Wire transcript | `SHA-256` | 32 B |
| Safety number | `SHA-512` | 64 B, lowercase hex |
| Backup passphrase/recovery KDF | `Argon2id` | §10 |
| Random | CSPRNG | OS/WebCrypto |
| Media STREAM | `crypto_secretstream_xchacha20poly1305` | header 24 B, chunk 64 KiB |

Чистый PQ без классики и классика без PQ в FCS-2 запрещены. Обе компоненты гибрида проверяются; отказ любой — отказ операции.

X25519: public keys — 32-byte u-coordinates; non-canonical values (≥ p) принимаются и редуцируются по RFC 7748, а не отвергаются. Операция отклоняется (`envelope_rejected` на конверте), если shared secret all-zero (low-order point). Ed25519 public keys проходят canonical point check библиотеки; отдельный X25519 canonical-encoding reject не вводится. ML-KEM-768: FIPS 203 implicit rejection; `ct_mlkem` ровно 1088 B. ML-DSA-65: production использует hedged signing с 32-byte `rnd` из CSPRNG; векторы фиксируют `rnd`; верификация принимает оба режима. Проверка обеих компонент обязательна и на клиенте, и на сервере.

---

## 3. Идентичности и device keys

### 3.1. Account identity (epoch)

Для каждой `keyEpochId` аккаунт имеет гибридную identity-пару:

```json
{
  "ed25519PublicKeyBase64Url": "...",
  "mlDsa65PublicKeyBase64Url": "..."
}
```

Приватные половины хранятся в encrypted key backup и на `active`-устройствах в sealed vault/native secure storage; в открытом виде, логах и телеметрии — никогда. Account identity подписывает device keys этой epoch; active-устройство обязано иметь свою account identity private key в sealed vault/native secure storage, чтобы подписывать `UserDeviceKey` и envelope-копию bundle (§3.2/§6.5). Account identity **не** выводится из root key.

### 3.2. Device key bundle

Каждое устройство публикует на сервере `UserDeviceKey` v2:

```json
{
  "version": 2,
  "bundleRevision": 1,
  "deviceKeyId": "uuid",
  "userUuid": "uuid",
  "deviceUuid": "uuid",
  "keyEpochId": "uuid",
  "identityDhPublicKeyBase64Url": "...",
  "signingEd25519PublicKeyBase64Url": "...",
  "signingMlDsa65PublicKeyBase64Url": "...",
  "signedPreKeyId": "uuid",
  "signedPreKeyDhPublicKeyBase64Url": "...",
  "signedPreKeyMlKemPublicKeyBase64Url": "...",
  "oneTimePreKeys": [
    {
      "preKeyId": "uuid",
      "dhPublicKeyBase64Url": "...",
      "mlKemPublicKeyBase64Url": "..."
    }
  ],
  "previewKey": {
    "keyId": "uuid",
    "dhPublicKeyBase64Url": "...",
    "mlKemPublicKeyBase64Url": "..."
  },
  "deviceSignature": {
    "ed25519Base64Url": "...",
    "mlDsa65Base64Url": "..."
  },
  "accountIdentity": {
    "ed25519PublicKeyBase64Url": "...",
    "mlDsa65PublicKeyBase64Url": "...",
    "signature": {
      "ed25519Base64Url": "...",
      "mlDsa65Base64Url": "..."
    }
  }
}
```

`previewKey` — объект или `null`. `null` означает, что устройство не поддерживает notification preview (web, D28); `null` входит в canonical bundle и обе подписи; сервер не выбирает такое устройство для preview (§14). Web-устройство публикует `previewKey: null`, а не фиктивный ключ.

`deviceKeyId = UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, "flora.fscp.v2.device-key|" + userUuid + "|" + deviceUuid + "|" + keyEpochId)`; UUID в нижнем регистре. `FLORA_NAMESPACE_DNS_SCOPE = 6ba7b810-9dad-11d1-80b4-00c04fd430c8`.

`bundleRevision` — монотонный `u64` (первый bundle — `1`), входит в canonical bundle и обе подписи; `deviceKeyId` от него не зависит. Pending bundle — revision `1`; active bundle после approve сохраняет revision `1`; первое изменение active bundle — revision `2`. Обновление active bundle — только через `PUT .../epochs/{keyEpochId}/devices/{deviceId}/bundle` (D42); сервер принимает `stored + 1`, lower/equal → `409 messaging.e2e.devices.bundle_revision_conflict`. Для in-flight envelopes registry принимает `bundleRevision == stored` или один из retained previous active bundle revisions (`FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS = 1800` — 30 min; покрывает 600 s lease TTL + 300 s freshness с запасом; более длинное окно не даёт correctness-выгоды, потому что non-replay send старше ±5 min отклоняется, а exact replay возвращает stored result) при точном равенстве security-полей: `deviceKeyId`, `userUuid`, `deviceUuid`, `keyEpochId`, `accountIdentity.ed25519PublicKeyBase64Url`, `accountIdentity.mlDsa65PublicKeyBase64Url`, `identityDhPublicKeyBase64Url`, `signingEd25519PublicKeyBase64Url`, `signingMlDsa65PublicKeyBase64Url`, `signedPreKeyId`, `signedPreKeyDhPublicKeyBase64Url`, `signedPreKeyMlKemPublicKeyBase64Url`; `previewKey` и `bundleRevision` могут быть старее, `deviceSignature`/`accountIdentity.signature` исключены (пересчитаны над пустым пулом). `PUT .../bundle` по-прежнему требует `stored + 1`. Retained set применяется только к первому acceptance/валидации не-stored wire (in-flight send до появления stored-записи); stored exact replay (§7.7) возвращает stored result независимо от retained set, включая состояние после eviction, а новый send требует новый `messageUuid` (D42). Envelope с revision вне retained set — `envelope_rejected` на клиенте и `400 messaging.e2e.wire.malformed_envelope` на сервере (§7.13).

**Подписи:**

- `deviceSignature` — гибридная подпись device signing key над canonical JSON `UserDeviceKey` без `deviceSignature`, где `accountIdentity`, если присутствует, сведён к двум public-key полям (без `signature`); для `pending` (`accountIdentity` отсутствует) preimage — bundle без `deviceSignature`; домен `flora.fscp.v2.device-key-bundle`.
- `accountIdentity.signature` — гибридная подпись account identity над тем же canonical JSON, что и `deviceSignature`, включая account identity public keys (без `signature`); домен `flora.fscp.v2.account-device-binding`. Оба preimage используют точные имена полей bundle (с суффиксом `Base64Url`).

Для `active` bundle обе подписи обязательны; устройство без валидной account-identity подписи не принимается. `pending` bundle (до approve/identity transfer) несёт только `deviceSignature`, а `accountIdentity` в JSON отсутствует (не `null`); он не используется для handshake/active-статуса (§3.4). Сервер принимает `accountIdentity` только если `ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` совпадают с `KeyEpochPublicIdentity` для `keyEpochId`; иначе bundle отклоняется. Клиент проверяет обе подписи и binding; safety number — OOB-anchor, registry — advisory.

**Account identity binding (D54).** `accountIdentity.ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` — security-поля bundle: они входят в оба подписанных preimage (§8), в retained-revision equality выше, в §6.5 comparison и в §7 step 13 registry comparison. Bundle с валидной device-подписью, но другими account identity keys для того же `(userUuid, keyEpochId)` относительно cached/registry/`KeyEpochPublicIdentity` — **identity rebind**: клиент отклоняет конверт (`envelope_rejected`), показывает key-change warning и сбрасывает verified/safety-number state; автоматического принятия нет. First-contact TOFU (anchor отсутствует) фиксирует anchor `(senderUserUuid, keyEpochId)` автоматически без пользовательского key-change warning/баннера (ADR-30); rebind warning остаётся обязательным и не отключается. Self-signed account identity без OOB safety-number/registry anchor не является trust anchor.

**Bundle states (D30).** `pending` — `deviceSignature` обязательна, `accountIdentity` отсутствует; bundle служит только для approve и D2D target wrap. `active` — обе подписи; только active bundle принимается в `handshake`/registry как sender/receiver. Переход pending → active: approve active-устройства + получение wrapped account identity material (из backup passphrase/recovery backup или D2D §10.4), после чего устройство публикует active bundle; approve без active bundle не даёт права handshake. Опубликованный active bundle содержит пул `oneTimePreKeys`; `previewKey` — объект или `null` (D39); `senderDeviceKeyBundle` в конверте — active-вариант с пустым `oneTimePreKeys` (§3.3); подпись/account binding проверяются на точной копии, а сравнение с registry исключает `oneTimePreKeys`. `status` (`pending|active|revoked`) — server-side lifecycle, не входит в подписанный bundle; API возвращает его отдельно от `UserDeviceKey`.

**Bundle update (D42).** Active device publishes an updated active bundle with `PUT .../epochs/{keyEpochId}/devices/{deviceId}/bundle`; body is `UserDeviceKey` v2 active, `bundleRevision == stored + 1`; server checks `deviceKeyId`/device/epoch/active, both signatures/account binding, `signedPreKey*` unchanged within epoch (D34), `oneTimePreKeys` ≤ 48, `previewKey` object|null, and stores latest; lower/equal revision → `409 messaging.e2e.devices.bundle_revision_conflict`; pending bundle cannot be updated via this endpoint. Leased/consumed OPK public halves stay in the published bundle until their TTL/decrypt window ends; `previewKey` rotation uses a new `keyId` and `bundleRevision + 1`, old private half retained ≤ 24 h. This is the only path for OPK pool replenishment and `previewKey` rotation.

**Серверный индекс identity (v2).** `KeyEpochPublicIdentity` для FCS-2 хранит обе половины account identity: `epochAccountIdentityPublicKeyBase64Url` (Ed25519) и `epochAccountIdentityMlDsa65PublicKeyBase64Url` (ML-DSA-65). Обе половины пишутся атомарно из `PUT key-backup`/`unlock-complete`/`POST epochs` v2 (адаптер — [`e2e_security.md`](e2e_security.md) §KeyEpochPublicIdentity); конфликт любой половины — `409`. v1-строки (Ed25519 only) остаются historical и не апгрейдятся.

### 3.3. Pre-keys

- **Lease request (D63).** `GET .../epochs/{keyEpochId}/devices/{deviceId}/pre-key` takes JSON body `{ recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId, idempotencyKey }` (body preferred; equivalent query parameters allowed only if the server exposes no body for `GET`); all four fields are required, UUID lowercase. `recipientDeviceKeyId` is the **requested deviceKeyId** used by §4 step 0; `recipientUserUuid`/`recipientDeviceUuid` must resolve to the same active device and that `deviceKeyId`. Missing/mismatched/unknown/invalid → `400 messaging.e2e.devices.prekey_lease_request_invalid`, no OPK reserved, no `available → reserved` transition. Same `idempotencyKey` returns the same lease/OPK (D43).

- `signedPreKey` (X25519 + ML-KEM-768) публикуется один раз на epoch; его поля входят в canonical `UserDeviceKey` и покрыты `deviceSignature` §3.2 — отдельной подписи signed pre-key нет.
- `oneTimePreKeys` (X25519 + ML-KEM-768) — пул в опубликованном `UserDeviceKey`; отправителю выдаётся **ровно один** OPK на `GET .../pre-key` (lease), атомарно `available → reserved`; lease response содержит published active bundle в подписанной форме §3.2 (полный `oneTimePreKeys`) и lease descriptor `{ leaseId, reservedByDeviceUuid, expiresAt, preKeyId }`; `leaseId` — opaque server idempotency handle, не trust anchor; sender проверяет обе подписи bundle на published-форме, вхождение `preKeyId`/public halves в подписанный `oneTimePreKeys`, `bundle.userUuid == recipientUserUuid`, `bundle.deviceUuid == recipientDeviceUuid`, `bundle.deviceKeyId == requested deviceKeyId`, `reservedByDeviceUuid == own deviceUuid` и `expiresAt > now` (D55); иначе abort/re-lease; смешивать bundle и OPK из разных выдач запрещено; `senderDeviceKeyBundle` в конверте содержит `oneTimePreKeys: []`. Сервер хранит `(preKeyId, recipientDeviceKeyId, senderDeviceUuid, leaseId, expiresAt)` и принимает OPK только от `reservedByDeviceUuid`.
- `FSCP_V2_RESERVED_PREKEY_TTL_SECONDS = 600` (10 минут); по истечении `reserved → discarded` (не возвращается в `available`, не выдаётся). Состояния `available|reserved|consumed|discarded` — серверный контракт (`FCS2-3a-2`). Выданный lease response (published bundle + descriptor) остаётся валиден до истечения TTL; rotation bundle не инвалидирует outstanding lease, но новые handshake используют новую выдачу. **Private material retention:** private half `reserved` OPK можно удалить после `discarded`; private half `consumed` OPK хранится до расшифровки всех сохранённых сообщений, ссылающихся на этот `preKeyId`; если таких сообщений ещё нет — до явного удаления истории пользователем (TTL lease её не удаляет); private half `signedPreKey` хранится на весь `keyEpochId` и на все outstanding lease. TTL lease не разрешает удалять `consumed` OPK или `signedPreKey` private material. Leased/consumed OPK public halves MUST remain in the published bundle until their TTL/decrypt window ends; otherwise an in-flight handshake referencing them is rejected by §6.5 despite a valid server lease (D42).
- Lease response contains `expiresAt`; `GET .../pre-key` takes `idempotencyKey` and returns the same lease/OPK on retry (no second OPK burned); send validates `expiresAt > now` in the same transaction as consume; expired lease → `400 messaging.e2e.wire.prekey_lease_expired`, no OPK consumed; client re-leases with a new `messageUuid`. `reserved → discarded` is atomic; client deletes the `reserved` private half only after server-confirmed `discarded` (D43).
- Lease rate-limit: ≤ 30/час на requesting device, ≤ 60/час на target device, burst ≤ 10/мин; при исчерпании — signed pre-key fallback (`oneTimePreKeyId = null`), send не блокируется. Значения — константы `FCS2-3a-2`, изменение — отдельным решением. Lease выполняется только для `active` bundle и только для `reservedByDeviceUuid` этого lease; `pending` bundle OPKs не выдаются и не используются в handshake.
- Принятый и записанный send с этим ключом переводит `reserved → consumed`; `consumed` не выдаётся повторно. `consumed` может повторно использоваться **только** тем же `senderDeviceUuid` и только в той же сессии (`sessionId`) для сообщений с тем же handshake; сервер хранит `consumedSenderDeviceUuid`/`consumedSessionId`. Другой sender/сессия — reject.
- При исчерпании one-time pre-keys используется signed pre-key; `oneTimePreKeyId = null`.
- Повторная выдача или повторное использование one-time pre-key запрещены на всех слоях: сервер (`reserved`/`consumed`), клиент (session records).
- `previewKey` публикуется вместе с bundle как объект или `null`; `null` — устройство без preview (web, D28), не выбирается сервером для preview; rotation — новый `keyId`/bundle; private halves — только native secure storage; preview TTL ≤ 24 ч.
- Лимиты bundle: `UserDeviceKey` ≤ `FSCP_V2_MAX_DEVICE_BUNDLE_BYTES = 131072` (128 KiB); `oneTimePreKeys` ≤ `FSCP_V2_MAX_ONE_TIME_PREKEYS = 48`; `previewKey` — объект или `null`, не более одного на device/epoch. Размер считается по canonical JSON: 48 OPK с ML-KEM-768 ≈ 84 KiB, фиксированная часть bundle ≈ 18 KiB.
- Активных устройств на `(userUuid, keyEpochId)` ≤ `FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH = 16`; enroll сверх лимита отклоняется до revoke.
- **Active set для recipients (revision 19).** «Активные устройства отправителя» для self-copy — только устройства со `status = active` и `UserDeviceKey.keyEpochId == envelope.keyEpochId`; устройства `locked`/`retired` epoch не включаются и не получают self-copy. При normal rotation (§3.7) старые epoch-устройства переводятся в `revoked`/inactive; иначе send отклоняется `409 messaging.e2e.wire.recipients_incomplete` по проверке §7 step 8 (active sender device with `keyEpochId != envelope.keyEpochId`).
- `pending`-устройства на `(userUuid, keyEpochId)` ≤ `FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH = 16`; TTL — `FSCP_V2_PENDING_DEVICE_TTL_SECONDS = 86400` (24 ч), после истечения pending reaped; сверх cap — `409 messaging.e2e.devices.pending_limit_exceeded`; pending bundle не участвует в handshake и не получает OPK lease.
- `FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH = 16` и `FSCP_V2_MAX_RECIPIENTS = 32`; максимум `(16 - 1) + 16 = 31` записей без self-entry и 32 с self-entry; self-entry допускается §6.3/§7.8; валидная пара под лимитами всегда помещается в 32; если `(senderDevices - 1) + receiverDevices > 32`, send отклоняется `400` `messaging.e2e.wire.recipients_limit_exceeded` (self-copy не выбрасывается). Изменение значений лимитов — отдельным решением.

### 3.4. Device enrollment и approve v2

- Новое устройство регистрируется как `pending` и становится `active` только по approve-подписи другого active-устройства той же epoch.
- Approve-подпись v2 — гибридная (Ed25519 + ML-DSA-65) над canonical payload:
  `flora.messaging.device-approve.v2 | userUuid | keyEpochId | newDeviceUuid | approvingDeviceUuid | newDeviceKeyId | newDeviceSigningEd25519PublicKey | newDeviceSigningMlDsa65PublicKey`.
  Payload — UTF-8; поля разделены литералом ` | `; ключи — base64url public keys; UUID — lowercase; `newDeviceKeyId` — UUID.
- Сервер проверяет обе подписи против сохранённого hybrid signing key approving-устройства; одной Ed25519-половины недостаточно. Approve record привязывает `newDeviceKeyId` + оба signing key; pending/active bundle принимается только с этими ключами; смена signing key требует нового approve.
- v1 approve (`device-approve.v1`, Ed25519) и `migrate-legacy` действуют только до `FCS2-G2`; v1 identity/устройства не мигрируют ([`ADR-26`](../adr/adr_26_fcs2_only_cutover.md)), после cutover устройство проходит v2 pending/approve.
- Pending bundle — только `deviceSignature`; approve подписывает signing keys; active bundle с `accountIdentity` публикуется после получения account identity material (backup passphrase/recovery backup или D2D §10.4). Approve без active bundle оставляет устройство `pending`.
- D2D target `pending` допускается. Source показывает target fingerprint (`deviceUuid`/`deviceKeyId` + signing-key fingerprint) и требует явное подтверждение пользователя. Автоматического approve/consent нет (D74): `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent` всегда отвечает `403 messaging.e2e.devices.auto_approve_disabled`, `GET .../pending-devices.autoApproveDeviceUuids` всегда `[]` (поле сохранено для совместимости). **Source обязан проверить approve-подпись active-устройства той же epoch над target signing keys и `deviceSignature` pending bundle до wrap; `deviceUuid`/`deviceKeyId` сами по себе trust anchor не являются** (§10.4). Approve вручную инициирует только доверенное устройство (D73); approve-подпись и crypto-проверки D30 не ослабляются; wire не меняется.
- Смена device signing key (re-enroll, recovery) — только новым `deviceUuid` (следовательно, новым `deviceKeyId` по §3.2) и новым bundle; повторное использование `deviceUuid` с другим signing key в той же epoch запрещено.
- **Optional new-device approval (D72, 2026-12-17).** Auth setting `requireNewDeviceApproval` is **off by default**: with approval off, a device that proves the account password activates directly (`allow_unapproved_activation` on active bundle write) and restores the password-backed backup; with approval on, a new pending device needs an approve record from a trusted device (active device of the current primary v2 epoch; an account with no primary epoch is trusted; the email-reset device is trusted until the next primary epoch). Toggling the setting requires a trusted device and an email verification code; an untrusted device with approval on can only use email password reset with history loss. Password reset locks the account per FSM, revokes every v2 device, ends sessions, clears approval records, records the resetting device as trusted until the next primary epoch (the marker is deleted when a new primary epoch is created) and leaves the setting unchanged.
- **History and chat protection from untrusted devices (D73, 2026-12-18).** Two Auth settings: `requireNewDeviceApproval` ("Защита истории чатов", default off) and `requireChatProtectionFromUntrustedDevices` ("Защита чатов от недоверенных устройств", default off). Effective history protection is `requireNewDeviceApproval OR requireChatProtectionFromUntrustedDevices`; enabling chat protection turns history protection on and locks it in the UI, disabling chat protection restores the stored history-protection value. A device is **trusted** when it is an active device of the current primary v2 epoch listed in `flora_core.user_trusted_devices_v2` (seeded for existing active devices; a device approved by a trusted device is trusted; password-reset device is trusted until the next primary epoch; no primary epoch ⇒ trusted). An untrusted device never confirms trust for another device: it cannot approve, cannot act as D2D recovery source, and every trust-granting request is bound to the cryptographically proved device. **History protection (implied by chat protection)** denies `key-backup` and `history-backup` GET/PUT/POST to untrusted devices (`403`); **chat protection** denies untrusted devices every chat-content route (conversations, messages send/read, unread-count, groups, group archive flags, chat-list overlay/folders, push-preview targets, media assets, legacy `/api/auth/conversations*`/`/api/auth/messages*`) and `FscpV2SendService` also refuses an untrusted `senderDeviceUuid` (`403`). After a trusted device approves a pending/active device, it becomes trusted and regains chat/history access. With both settings off the pre-existing behavior stays: any authenticated session reads history, no request proof is required.
- **Per-request device proof (D73, 2026-12-18).** Protected routes verify the closed JSON header `X-Flora-Device-Proof`: `{ deviceUuid, timestampUnixSeconds, nonceBase64Url, ed25519SignatureBase64Url, mlDsa65SignatureBase64Url }` (all fields required, unknown fields rejected; nonce is strict unpadded base64url of exactly 16 bytes). The hybrid Ed25519 + ML-DSA-65 signature covers the canonical preimage `flora.fscp.v2.device-request-proof.v1 | <UPPERCASE METHOD> | <exact pathAndQuery> | <timestampUnixSeconds> | <canonicalNonceBase64Url>` with newline (`\n`) separators (`domain\nMETHOD\npathAndQuery\ntimestamp\nnonce`). The server reads the method and exact received `pathAndQuery` (including query string), checks `|now − timestamp| ≤ 300 s`, resolves a non-revoked device record (pending or active) of the current primary v2 epoch for `(userUuid, deviceUuid)`, verifies both signature halves against the stored device bundle signing keys, and consumes the nonce exactly once per `(userUuid, deviceUuid, nonceBase64Url)` in `flora_core.user_device_request_nonces_v2` (expired rows are pruned; expiry = now + 2×300 s + 60 s). Failure is `403` with `{ error }` (store/port failure is `500`, fail closed). Enforcement: while any protection is on, `key-backup`/`history-backup`, approve and recover-key require the proof; `deviceUuid` in query/path and `approvingDeviceUuid`/`sourceDeviceUuid` in the body must equal the proved device, otherwise `403`. `approve` additionally requires the proved approving device to be trusted. `POST recover-key` requires a trusted proved source matching `sourceDeviceUuid`; `GET recover-key` binds the proof to the target `deviceUuid`. `auto-approve-consent` is disabled (D74) and returns `403 messaging.e2e.devices.auto_approve_disabled` unconditionally. Proof verification is skipped on non-protected routes and when no v2 primary epoch exists for the account (no v2 device registry).

### 3.5. Cutover bootstrap existing v1 account (D18)

- Existing v1 account в состоянии `active`, `locked` (после fresh account recovery) или `active_new_epoch` без v2 primary epoch получает **new v2 primary epoch**; account reset не выполняется. v1 identity не апгрейдится: старые epochs остаются `locked|retired`, их material не читается.
- Единственный путь — one-time `POST .../epochs` из `active`/`locked`/`active_new_epoch` без v2 primary epoch (расширение `FCS2-1a`) с v2 `UserE2EKeyBackup` и полным `UserDeviceKey` v2 bundle (`newDeviceKeyBundle`) в теле. Обязательны `newEpochAccountIdentityPublicKeyBase64Url` (Ed25519), `newEpochAccountIdentityMlDsa65PublicKeyBase64Url` (ML-DSA-65), `newDeviceKeyId` и hybrid-подписи Ed25519 + ML-DSA-65; точные DTO-поля — `FCS2-3a-1`. **D46:** отдельных подписей `POST epochs` нет — обязательны `deviceSignature` и `accountIdentity.signature` нового active `newDeviceKeyBundle`; дополнительные signature-поля запроса отклоняются.
- **Первый active v2 device (D21):** в one-time bootstrap сервер проверяет `newDeviceKeyBundle` по §3.2 (обе подписи, account identity = identity новой epoch), `newDeviceKeyId`/`userUuid`/`deviceUuid`/`keyEpochId` совпадают с запросом и `newDeviceKeyBundle`, и атомарно переводит это устройство в `active` как genesis-device новой v2 epoch. Это единственное исключение из §3.4; последующие устройства — только pending/approve active-устройства. Ошибка любой проверки — `400`/`409`, epoch не создаётся.
- Guard: запрос принимается только для v1-аккаунта без v2 primary epoch, один раз; idempotency key обязателен. `recovering`/`frozen` → `409`; повтор, второй bootstrap и вызов при уже созданном v2 primary epoch → `409` `messaging.e2e.epochs.not_allowed_in_current_account_state`. `uxConfirmationId` обязателен; для `locked` — fresh account recovery и явное data-loss сообщение; UX — явный.
- Для `active` bootstrap требуется fresh step-up: повторная аутентификация пароля + MFA/recovery factor и `accountRecoverySessionId`/эквивалент; одной account-сессии недостаточно. Запрос без step-up → `403` `messaging.e2e.epochs.step_up_required`; для `locked`/`active_new_epoch` — fresh recovery. Это D29.
- После перехода: devices — только v2 pending/approve; сообщения — только новая `keyEpochId`; v1 backup/recovery/history не читаются (`Не удалось расшифровать`).
- Security review FSM-перехода и negative-тесты one-time/repeat/active/locked/active_new_epoch/v1-identity обязательны; синхронизация — [`e2e_security.md`](e2e_security.md) §`POST epochs`.
- **Mobile-first bootstrap (ADR-30):** bootstrap first v2 primary epoch для legacy-аккаунта без v2 primary epoch может инициироваться mobile-клиентом через bridge v10 `fscp.v2.bootstrapEpoch` → kernel `bootstrap_epoch_v2` в native-store; passphrase генерируется внутри Rust из OS CSPRNG, хранится в native secure storage и на сервер/Auth/логи не попадает, salt/nonce/root key/identity keys генерируются там же; passphrase/private halves/derived keys не пересекают bridge (`ffi_abi.md` §6), в JS уходят только публичные ids и sealed POST body через host transport operation `postEpochs` (закрытая таблица операций, без URL/токенов). Web bootstrap остаётся альтернативой; серверный контракт `POST .../epochs` и state guards §3.5/§3.6 (включая D29 step-up для `active`) не меняются. **v12/D72:** password-bound вариант `fscp.v2.bootstrapEpochWithPassword` шифрует первый backup паролем аккаунта (password-backed backup); random passphrase остаётся fallback без пароля.

### 3.6. Initial epoch нового v2-аккаунта (D32)

- Новый аккаунт после cutover начинает в `not_initialized` и создаёт **первую v2 primary epoch** одним one-time `POST .../epochs` (отдельный init endpoint не вводится). Запрос несёт `idempotencyKey`, `uxConfirmationId`, `newKeyEpochId`, `newEpochAccountIdentityPublicKeyBase64Url` (Ed25519), `newEpochAccountIdentityMlDsa65PublicKeyBase64Url` (ML-DSA-65), `newDeviceKeyId`, полный active `newDeviceKeyBundle` и v2 `UserE2EKeyBackup`; `accountRecoverySessionId`/`stepUpToken` не требуются (аккаунт только что аутентифицирован), но idempotency и UX обязательны. Отдельных подписей запроса нет: обязательны `deviceSignature` и `accountIdentity.signature` нового active bundle (D46).
- Сервер: state `not_initialized`; нет существующей key epoch/backup; `newKeyEpochId` уникален; backup v2, hybrid identity (обе половины), bundle §3.2 и account identity новой epoch согласованы; первый device становится `active` genesis-device в той же транзакции (D21); primary epoch устанавливается атомарно. Повтор с другим телом, второй init и вызов вне `not_initialized` → `409 messaging.e2e.epochs.not_allowed_in_current_account_state`; без idempotency key — `400`. Exact replay с тем же `idempotencyKey` и идентичным телом — idempotent, возвращает сохранённый результат; иначе 409.
- После успеха: `not_initialized -> active`; устройства — только v2 pending/approve; сообщения — только новая `keyEpochId`; v1 identity/backup не читаются.
- **Mobile-first bootstrap (ADR-30):** для `not_initialized` (и legacy-аккаунта без v2 primary epoch — то же bootstrap-условие) первую v2 primary epoch может создавать mobile через bridge v10 `fscp.v2.bootstrapEpoch` → `bootstrap_epoch_v2` в native-store; passphrase/ключи генерируются внутри Rust (OS CSPRNG), хранятся в native secure storage, не пересекают bridge и не попадают на сервер/Auth/логи; наружу — только публичные ids и sealed POST body через `postEpochs`; web bootstrap остаётся альтернативой, серверный `POST .../epochs` не меняется. **v12/D72:** password-bound `fscp.v2.bootstrapEpochWithPassword` seals the first backup with the account password.

---

### 3.7. Normal v2 epoch rotation after cutover (D41)

- A v2 account with a v2 primary epoch that enters `locked` after fresh account recovery may create **one** new v2 primary epoch via `POST .../epochs` with the v2 field set (`newKeyEpochId`, new hybrid identity both halves, `newDeviceKeyId`, full active `newDeviceKeyBundle`, v2 `keyBackup`, `idempotencyKey`, `uxConfirmationId`, `accountRecoverySessionId`). A separate init endpoint is not introduced.
- Server: state `locked`; current v2 primary exists; old primary → `locked|retired`; **devices of the old primary epoch → `revoked`/inactive in the same transaction**; new primary set atomically; first device is genesis active; subsequent devices pending/approve; new backup watermark/revision start at `1`; old v2 backup/recovery records remain opaque; old history is unreadable (`Не удалось расшифровать`); v1 identity is absent.
- Repeat in the same lock transition, after `active_new_epoch`, or with a different body/idempotency key → `409 messaging.e2e.epochs.not_allowed_in_current_account_state`; exact replay with the same idempotency key/body returns the stored result. `recovering`/`frozen` → 409. UX confirmation and data-loss message are mandatory.
- This is not the v1 cutover bootstrap §3.5 and not the new-account initial epoch §3.6; it is the post-cutover normal epoch rotation. Vector: `fscp_v2_normal_epoch_rotation`.

## 4. Handshake — PQXDH

Инициатор A, получатель B, пара устройств.

Нотация: `X25519(a, B)` — приватный ключ `a` и публичный ключ `B`; в transcript `IK_DH_A`/`IK_DH_B` — публичные ключи; `IK_DH_B_priv`/`SPK_DH_B_priv`/`OPK_DH_B_priv` — приватные половины получателя.

0. A получает lease response B: published active bundle в подписанной форме §3.2 + lease descriptor с `preKeyId` (§3.3); `requested deviceKeyId` — `recipientDeviceKeyId` из lease request (§3.3); bundle и OPK обязаны быть из одной выдачи; проверяет §3.2: обе подписи, account-identity binding, `keyEpochId`, `deviceKeyId`, `bundle.userUuid == recipientUserUuid`, `bundle.deviceUuid == recipientDeviceUuid`, `bundle.deviceKeyId == requested deviceKeyId`, что `preKeyId`/public halves входят в подписанный `oneTimePreKeys`, `reservedByDeviceUuid == senderDeviceUuid` и `expiresAt > now` (D55); при отсутствии registry-записи — TOFU по account-identity-подписанному bundle: first-contact anchor фиксируется автоматически без UI key-change warning/баннера (ADR-30); rebind остаётся key-change warning. Несовпадение — abort до Encaps. Сервер не является доверенным источником bundle.
0a. B получает `senderDeviceKeyBundle` из конверта (или registry) и проверяет §3.2: обе подписи, account-identity binding, `keyEpochId`, `deviceKeyId`; `bundle.identityDhPublicKeyBase64Url` — это `IK_DH_A`. B проверяет `handshake.ephemeralPublicKeyBase64Url` (32 B), `handshake.recipientDeviceKeyId` == собственный `deviceKeyId`, `recipientSignedPreKeyId`/`recipientOneTimePreKeyId` — свои pre-key. Несовпадение — abort до DH.

**Входы B (публичные):** `IK_DH_B`, `IK_SIG_B`, `SPK_DH_B`, `SPK_KEM_B`, `OPK_DH_B`/`OPK_KEM_B` (если выдан).

1. A генерирует ephemeral `EK_A` (X25519).
2. Классические DH:
   ```text
   DH1 = X25519(IK_DH_A, SPK_DH_B)
   DH2 = X25519(EK_A, IK_DH_B)
   DH3 = X25519(EK_A, SPK_DH_B)
   DH4 = X25519(EK_A, OPK_DH_B)      # только если OPK выдан
   ss_x25519 = DH1 || DH2 || DH3 || DH4  # DH4 только при OPK; без OPK — DH1||DH2||DH3
   ```

   B вычисляет те же значения: `DH1 = X25519(SPK_DH_B_priv, IK_DH_A)`, `DH2 = X25519(IK_DH_B_priv, EK_A)`, `DH3 = X25519(SPK_DH_B_priv, EK_A)`, `DH4 = X25519(OPK_DH_B_priv, EK_A)` (только если OPK выдан); `ss_mlkem = ML-KEM-768.Decaps(OPK_KEM_B_priv или SPK_KEM_B_priv, ct_mlkem)`. `IK_DH_A` берётся из проверенного bundle, `EK_A` — из `handshake`.
3. PQ KEM:
   ```text
   (ss_mlkem, ct_mlkem) = ML-KEM-768.Encaps(OPK_KEM_B)  # если OPK выдан
   (ss_mlkem, ct_mlkem) = ML-KEM-768.Encaps(SPK_KEM_B)  # иначе
   ```

   В transcript `lp(SPK_KEM_B или OPK_KEM_B)` — KEM public key, на который выполнен Encaps: `OPK_KEM_B` при выданном OPK, иначе `SPK_KEM_B`; `lp(oneTimePreKeyId или empty)` — соответствующий `preKeyId` или empty.

   При `oneTimePreKeyId = null` `DH4` отсутствует: `IKM = DH1 || DH2 || DH3 || ss_mlkem` (96 + 32 B). Нулевая заглушка вместо `DH4` запрещена.
4. Transcript:
   ```text
   transcript = SHA-256(
     "flora.fscp.v2.pqxdh" ||
     lp(senderUserUuid) || lp(senderDeviceUuid) ||
     lp(recipientUserUuid) || lp(recipientDeviceUuid) ||
     lp(IK_DH_A) || lp(IK_DH_B) ||
     lp(EK_A) || lp(SPK_DH_B) ||
     lp(OPK_DH_B или empty) ||
     lp(SPK_KEM_B или OPK_KEM_B) || lp(ct_mlkem) ||
     lp(signedPreKeyId) || lp(oneTimePreKeyId или empty)
   )
   ```
   `lp(x)` — `u16` big-endian длина + байты; UUID — lowercase UTF-8.

   `transcript` — 32-byte digest. `sessionId = b64u(SHA-256(UTF8("flora.fscp.v2.session-id") || transcript))`; `initiatorDeviceUuid = senderDeviceUuid` (A). B вычисляет тот же `sessionId` после DH/KEM (шаги 2–3); `handshake.sessionIdBase64Url` обязан совпасть до создания/продвижения session state и до decrypt, иначе abort (`envelope_rejected`).
5. Root:
   ```text
   SK = HKDF-SHA-256(salt = 0^32, IKM = ss_x25519 || ss_mlkem,
                     info = UTF8("flora.fscp.v2.root") || transcript,
                     L = 32)
   ```

   B вычисляет тот же `SK` из тех же входов; порядок IKM фиксирован.
6. A: `DHs = new X25519`; `DHr = SPK_DH_B`; `RK || CKs = KDF_RK(SK, X25519(DHs, DHr))`; `CKr = empty`. Публичный `DHs` — `ratchetHeader.dhPublic` первого сообщения (не `handshake.ephemeralPublicKey`, который относится только к X3DH).
7. B: `DHs = SPK_DH_B` (keypair); `DHr = ratchetHeader.dhPublic` (ratchet public A); `RK || CKr = KDF_RK(SK, X25519(SPK_DH_B_priv, DHr))`; `CKs = empty`. При первом ответе B выполняет DH ratchet, генерирует новый `DHs`, `RK' || CKs = KDF_RK(RK, X25519(DHs, DHr))`.

Порядок IKM фиксирован: классическая компонента первая, PQ вторая. Подмена `ct_mlkem` уводит получателя на другой `SK` (FIPS 203 implicit rejection), AEAD не открывается. `X25519` shared secret all-zero (low-order point) отвергается до `HKDF`; non-canonical u-coordinates редуцируются по RFC 7748 (§2).

---

## 5. Double Ratchet

### 5.1. KDF

```text
KDF_RK(RK, dh_out) =
  okm = HKDF-SHA-256(salt = RK, IKM = dh_out, info = UTF8("flora.fscp.v2.ratchet"), L = 64)
  RK' = okm[0..32]
  CK  = okm[32..64]

KDF_CK(CK) =
  MK   = HMAC-SHA-256(CK, 0x01)
  CK'  = HMAC-SHA-256(CK, 0x02)
```

`MK` — 32-byte per-message ratchet key. `MK` не используется как body key напрямую: тело шифруется случайным `bodyKey`, а `bodyKey` заворачивается ratchet-ключом каждого получателя (§7.3).

### 5.2. Header

```json
{
  "sessionIdBase64Url": "...",
  "dhPublicBase64Url": "...",
  "pn": 0,
  "n": 0
}
```

- `sessionId` — идентификатор handshake-сессии (32 B, §4); связывает ratchet-цепочку с PQXDH transcript и обеими epoch/identity;
- `dhPublic` — текущий ratchet public отправителя (32 B);
- `pn` — количество сообщений в предыдущей sending chain;
- `n` — номер сообщения в текущей sending chain.

Header входит в `recipientAad` (recipient wrap). `bodyAad` содержит только message-level поля §6.3: тело шифруется один раз и общее для всех recipients, поэтому ratchet header не входит в body AAD.

`initiatorDeviceUuid` в `ratchetHeader` **не** входит; он хранится в session state/backup (§5.4/§10.1). `sessionId` уже связывает сессию с PQXDH transcript.

### 5.3. Пропущенные сообщения

- Получатель хранит skipped message keys в памяти/локальном хранилище.
- Максимум `FSCP_V2_MAX_SKIPPED_KEYS = 512` на сессию; максимум forward jump `FSCP_V2_MAX_RATCHET_JUMP = 512` (D60/D62: 512 canonical-JSON entries ≤ ~68 KiB decoded, `ratchetStateBase64Url` ≤ 96 KiB encoded; 1000 не помещаются).
- Превышение — ошибка `ratchet_limit_exceeded`; сессия не продвигается.
- Успешный decrypt сбрасывает счётчик key-mismatch; `FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD = 3` подряд `key_mismatch_suspect` от одного peer device → `compromised_local` только для этой сессии. Другие сессии/устройства не затрагиваются; это ограничивает DoS.
- Точный дубль уже обработанного входящего сообщения — `(senderDeviceUuid, messageUuid)` или `(sessionId, dhPublic, n)` — отбрасывается идемпотентно **до** decrypt/unwrap и не увеличивает счётчик `key_mismatch_suspect`; replay старого валидного wire не переводит сессию в `compromised_local` (D37).

### 5.4. Session state

Для `(conversationUuid, ownDeviceUuid, peerUserUuid, peerDeviceUuid, sessionId)`: ключ сессии не содержит один `keyEpochId`, потому что у участников независимые per-user epochs; включение epoch одной стороны сделало бы ключ разным на двух концах. `sessionId` уже связывает сессию с PQXDH transcript. State/backup хранит `initiatorDeviceUuid`, `initiatorKeyEpochId` и `responderKeyEpochId`; `keyEpochId` конверта — собственная текущая primary epoch отправителя, epoch получателя — в `recipientDeviceKeyId`. Сериализованный ratchet state (§10.1) содержит оба epoch-поля; `fscp_v2_session_epoch_state` проверяет state и backup.

| Состояние | Условие | Поведение |
| --- | --- | --- |
| `uninitialized` | нет локального session state для `sessionId` | сообщение без handshake отклоняется как `key_mismatch_suspect`; первое сообщение сессии содержит handshake |
| `ready` | локальный state создан (initiator) или handshake/open успешен (responder) | обычный обмен; duplicate handshake с тем же `sessionId`/transcript — idempotent, state не сбрасывается |
| `compromised_local` | revoke, смена identity, reset, 3 подряд key-mismatch от этого peer device | исходящие **этой сессии** приостановлены; re-handshake — новый `sessionId`; старые сессии — только decrypt |

**Session establishment (D31).** Отправитель шлёт `handshake` в каждом сообщении сессии, пока не получил валидное сообщение peer с тем же `sessionId`; после этого `handshake = null`. Получатель принимает handshake из любого сообщения, не только из первого; duplicate handshake с тем же `sessionId` и transcript идемпотентен. Handshake с тем же `sessionId`, но другим вычисленным transcript невозможен по деривации (`sessionId = SHA-256(domain || transcript)`); любое несовпадение `handshake.sessionIdBase64Url`/transcript — `envelope_rejected`. Отдельный `handshake_session_conflict` не вводится. Сообщение с неизвестным `sessionId` без handshake отклоняется как `key_mismatch_suspect`; устройство инициирует новую сессию с новым `sessionId`.

**Одновременная инициация.** Обе стороны хранят обе направленные сессии. Preferred outgoing — сессия с минимальным `sessionId` (lexicographic) среди `ready`; до появления обеих известных сессий исходящие идут в собственную инициированную. `initiatorDeviceUuid` хранится в state/backup. Потерянное первое сообщение покрывается повторением handshake; out-of-order после handshake — skipped keys §5.3.

**Initiator ready (M16).** После успешной деривации `SK` и отправки первого handshake инициатор A имеет локальный session state и считается `ready` для приёма; `uninitialized` применяется только при отсутствии локального state. Ответчик B, получивший handshake, отвечает без `handshake`; A обязан принять такой ответ, не требуя inbound handshake. Вектор — `fscp_v2_initiator_ready`.

Wire не переиспользует долгоживущий shared secret: ratchet продвигается на каждом сообщении.

---

## 6. DM wire

```text
fscp2:<base64url(UTF-8 JSON MessageEnvelopeV2)>
```

base64url без padding. Legacy API-поля `encryptedForReceiver` и `encryptedForSender` содержат **одинаковую** строку `fscp2:…`.

### 6.1. MessageEnvelopeV2

```json
{
  "version": 2,
  "cryptoSuite": "FCS-2",
  "messageUuid": "uuid",
  "conversationUuid": "uuid",
  "keyEpochId": "uuid",
  "senderUserUuid": "uuid",
  "senderDeviceUuid": "uuid",
  "messageKeyId": "uuid",
  "createdAt": "utc-iso8601",
  "recipients": [
    {
      "userUuid": "uuid",
      "deviceUuid": "uuid",
      "recipientDeviceKeyId": "uuid",
      "ratchetHeader": {
        "sessionIdBase64Url": "...",
        "dhPublicBase64Url": "...",
        "pn": 0,
        "n": 0
      },
      "handshake": {
        "version": 2,
        "sessionIdBase64Url": "...",
        "recipientDeviceKeyId": "uuid",
        "recipientSignedPreKeyId": "uuid",
        "recipientOneTimePreKeyId": "uuid-or-null",
        "ephemeralPublicKeyBase64Url": "...",
        "kemCiphertextBase64Url": "..."
      },
      "keyAead": {
        "name": "xchacha20-poly1305",
        "nonceBase64Url": "..."
      },
      "wrappedBodyKeyBase64Url": "..."
    }
  ],
  "senderDeviceKeyBundle": null,
  "ciphertextBase64Url": "...",
  "aead": {
    "name": "xchacha20-poly1305",
    "nonceBase64Url": "..."
  },
  "senderSigningPublicKey": {
    "ed25519Base64Url": "...",
    "mlDsa65Base64Url": "..."
  },
  "senderSignature": {
    "ed25519Base64Url": "...",
    "mlDsa65Base64Url": "..."
  },
  "frankTagBase64Url": null
}
```

- `handshake` присутствует в каждом сообщении сессии, пока отправитель не получил валидное сообщение от получателя с тем же `sessionId`; после этого `null`. Дублирующий handshake идемпотентен; `handshake.sessionIdBase64Url` обязан совпадать с `ratchetHeader.sessionIdBase64Url` и вычисленным из transcript `sessionId`. `handshake.version` — версия handshake-подсхемы; в FCS-2 равна `2`.
- `keyEpochId` — текущая primary epoch **отправителя**; epoch получателя определяется `recipientDeviceKeyId` и может отличаться. `senderDeviceKeyBundle.keyEpochId` обязан совпадать с полем конверта; получатель не требует, чтобы `keyEpochId` совпадал с его собственным epoch.
- `senderDeviceKeyBundle` **всегда присутствует**; `null` — если все `handshake` равны `null`; один bundle на конверт, не копия на каждого получателя. `senderDeviceKeyBundle.oneTimePreKeys` MUST быть пустым: пул OPK в конверт не входит; `bundleRevision` входит в bundle и в canonical envelope.
- `recipients[]` сортируется по `(userUuid, deviceUuid)` в нижнем регистре **до** подписи.
- `messageUuid` и `messageKeyId` — UUIDv7.
- `senderDeviceUuid` — реальный per-device UUID; bootstrap sentinel v1 не используется.
- `recipientDeviceKeyId` — `deviceKeyId` получателя из `UserDeviceKey` v2.

### 6.2. Plaintext тела

```json
{
  "type": "blocks",
  "version": 2,
  "blocks": [
    { "kind": "text", "body": "message text" }
  ],
  "clientCreatedAt": "utc-iso8601",
  "replyTo": {
    "messageUuid": "uuid",
    "authorDisplayName": "string",
    "preview": "string"
  },
  "frankingKeyBase64Url": null
}
```

`replyTo` **отсутствует**, если ответа нет; `null` не используется. При наличии — объект с `messageUuid`/`authorDisplayName`/`preview`; unknown fields — `malformed_plaintext`. `frankingKeyBase64Url` — `null` или 32-byte base64url. `blocks` не может быть пустым (`malformed_plaintext`).

`kind ∈ {text, voice, image, video}`; `kind` вне множества → `malformed_plaintext` (v2 strict; placeholder не создаётся). Медиа-блок — объект `{ "kind": "image|voice|video", "assetUuid": "uuid", "encryption": { ... §11 } }`; поле `body` в медиа-блоке отсутствует, `assetUuid`/`encryption` обязательны, unknown fields — `malformed_plaintext`; байты ассета в plaintext не входят. Паддинг — `padPlaintextJsonV2`: compact JSON object; `PAD_FIELD_OVERHEAD_BYTES = 9`; `withOverhead = utf8Length + 9`; `step = 256`, если `withOverhead <= 4096`, иначе `1024`; `bucket = ceil(withOverhead / step) * step`; `padLen = bucket - utf8Length - 9`; вставить `,"pad":"` + `"0" * padLen` + `"` перед финальной `}`. Вход обязан оканчиваться `}`; иначе ошибка. Байты совпадают с v1 `padPlaintextJsonV1` для того же JSON. Legacy text-форма не принимается: v1 retired.

### 6.3. Body и key wrap

```text
bodyKey = random(32)
bodyAad = "flora.messaging.message.v2 | conversationUuid | keyEpochId | messageUuid |
          messageKeyId | senderUserUuid | senderDeviceUuid | createdAt | FCS-2 | frank:<tag-or-"->"
bodyCipher = XChaCha20-Poly1305(bodyKey, nonce24, aad=UTF8(bodyAad), pt=UTF8(paddedPlaintext))
```

Для каждого recipient `R`:

```text
recipientAad = "flora.messaging.recipient-key-envelope.v2 | conversationUuid | keyEpochId |
               messageUuid | messageKeyId | senderUserUuid | senderDeviceUuid |
               recipientUserUuid | recipientDeviceUuid | recipientDeviceKeyId | sessionId |
               dhPublic | pn | n | frank:<tag-or-"->"
wrappedBodyKey = XChaCha20-Poly1305(MK_R, nonce24, aad=UTF8(recipientAad), pt=bodyKey)
```

`frank:` — точная форма: `frank:<base64url-tag>` при наличии тега, `frank:-` при `null`; промежуточных форм нет. `MK_R` — ratchet message key пары `(senderDevice, recipientDevice)` на шаге `(dhPublic, pn, n)`. Тело шифруется один раз; `bodyKey` заворачивается для каждого устройства. Self-copy для остальных активных устройств отправителя обязателен; отправляющее устройство хранит `bodyKey` локально и может не включать запись для себя.

### 6.4. Подпись

```text
canonical = canonicalJson(MessageEnvelopeV2 без senderSignature)
edSig = Ed25519.sign(senderSigningEd25519Priv, UTF8("flora.messaging.envelope-signature.v2 | " + canonical))
mlDsaSig = ML-DSA-65.sign(senderSigningMlDsa65Priv, UTF8("flora.messaging.envelope-signature.v2 | " + canonical))
```

Обе подписи обязательны. `canonical` — объект §8; preimage — правило §8 (`domain + " | " + canonical`). `senderSigningPublicKey` входит в подписанный объект. Получатель проверяет обе подписи и совпадение ключа с account-identity binding; несовпадение — отклонить. **Verify order:** bundle/account binding, `senderSigningPublicKey` и обе подписи проверяются **до** unwrap/decrypt; при отсутствии registry и cached account-bound bundle — reject, кроме first-contact TOFU по account-identity-signed bundle: anchor `(senderUserUuid, keyEpochId)` фиксируется автоматически без пользовательского key-change warning/баннера (ADR-30); key-change warning при `rebind` (§6.5/D54) остаётся обязательным и не отключается.

### 6.5. Проверки получателя

- `handshake` принимается только с `recipientSignedPreKeyId`/`recipientOneTimePreKeyId`, принадлежащими собственному опубликованному bundle; чужой/неизвестный id — `envelope_rejected`.
- `recipientDeviceKeyId` равен `deviceKeyId` собственного устройства (epoch входит в `deviceKeyId`); иначе `envelope_rejected`. `keyEpochId` конверта — epoch отправителя; он не обязан совпадать с собственным `keyEpochId` получателя.
- `handshake.recipientDeviceKeyId` равен `recipientDeviceKeyId` записи и `deviceKeyId` собственного устройства; иначе `envelope_rejected`.
- `ratchetHeader.sessionIdBase64Url` — 32 B; при наличии `handshake` равен `handshake.sessionIdBase64Url`, иначе соответствует сохранённой `ready`-сессии; неизвестный `sessionId` без handshake — `key_mismatch_suspect`, устройство инициирует новую сессию.
- `handshake.sessionIdBase64Url` равен `b64u(SHA-256(UTF8("flora.fscp.v2.session-id") || transcript))`; несовпадение — `envelope_rejected`. Duplicate handshake с тем же `sessionId`/transcript идемпотентен; несовпадение `sessionId` с вычисленным transcript — `envelope_rejected` (отдельный `handshake_session_conflict` не вводится).
- `senderSigningPublicKey` и `senderDeviceKeyBundle` обязаны совпадать с registry-записью `senderDeviceUuid` (сравнение bundle исключает `oneTimePreKeys`: envelope copy — active-вариант с пустым пулом, подписи пересчитаны); при отсутствии registry-записи — с account-identity-подписанным bundle; первый contact anchor `(senderUserUuid, keyEpochId)` фиксируется автоматически без UI-предупреждения (ADR-30), а несовпадение с ранее зафиксированным anchor (rebind) даёт reject + key-change warning (D54).
- `senderDeviceKeyBundle` сравнивается с cached/registry bundle по security-полям §3.2 (`deviceKeyId`/`userUuid`/`deviceUuid`/`keyEpochId`/`identityDhPublicKeyBase64Url`/signing keys/`signedPreKey*`/`accountIdentity` public keys); `bundleRevision == known` или revision из cached previous-bundle history клиента (пополняется предыдущими fetch/lease); произвольная более старая revision отклоняется; `previewKey` различие — advisory; `deviceSignature`/`accountIdentity.signature` проверяются на envelope-копии и не сравниваются с registry.
- Если `senderDeviceKeyBundle` не `null`: `bundle.userUuid == senderUserUuid`, `bundle.deviceUuid == senderDeviceUuid`, `bundle.keyEpochId == keyEpochId`, `bundle.accountIdentity.ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` == cached/registry account identity для `(senderUserUuid, keyEpochId)`, `bundle.signingEd25519PublicKeyBase64Url`/`bundle.signingMlDsa65PublicKeyBase64Url` == `senderSigningPublicKey`; иначе `envelope_rejected`. Расхождение только account identity keys при валидной device-подписи — identity rebind: reject + key-change warning + сброс verified/safety-number state (D54); warning обязателен и не отключается.
- Точный дубль уже обработанного сообщения — `(senderDeviceUuid, messageUuid)` или `(sessionId, dhPublic, n)` — отбрасывается идемпотентно до unwrap и не увеличивает `key_mismatch_suspect` (D37).
- При `compromised_local`/`uninitialized` сессия пересоздаётся новым handshake: при доступном OPK — только со свежим OPK; если OPK недоступен (пул/rate-limit), допускается signed-pre-key fallback (`oneTimePreKeyId = null`) с key-change warning и записанным residual risk; re-handshake с уже `consumed` pre-key отклоняется (`consumed` допускается только для повторения того же `sessionId`/handshake); новый handshake с pre-key, уже использованным в другой локальной сессии, отклоняется; `reserved` — ожидаемое состояние выданного OPK (§3.3/§7.10).
- Ratchet header с `n`/`pn` выше лимитов §5.3 — `ratchet_limit_exceeded`, состояние не продвигается.

---

## 7. Серверная валидация

Сервер **не расшифровывает** payload. Нормативная последовательность:

1. dual-wire: `encryptedForReceiver == encryptedForSender` (Ordinal);
2. непусто; ≤ `FSCP_V2_MAX_WIRE_CHARS = 300000`; префикс `fscp2:`;
3. base64url → inner JSON ≤ `FSCP_V2_MAX_INNER_BYTES = 220000`; корень — объект;
4. `version == 2`; `cryptoSuite == "FCS-2"`;
5. `senderUserUuid` == аутентифицированный отправитель; `senderDeviceUuid` — активное устройство отправителя в registry (запись `UserDeviceKey` v2 обязательна; `pending`/`revoked`/отсутствие — `400 messaging.e2e.wire.malformed_envelope`; server-side TOFU не применяется). **Exact replay exception (D37):** active-проверка `senderDeviceUuid` не применяется к stored exact replay — lookup шага 7 выполняется до неё и возвращает stored result для `pending`/`revoked` device или non-current epoch (wire провалидирован при первом acceptance);
5a. `messageUuid`/`messageKeyId` — UUIDv7 (version/variant bits); `createdAt` — точный формат §8; freshness проверяется на шаге 7b; иначе `400` `messaging.e2e.wire.malformed_envelope`;
6. `conversationUuid` == `UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, "<minUuid>|<maxUuid>|fscp-dm-v1")` для DM; `minUuid`/`maxUuid` — lowercase user UUID в лексикографическом порядке, разделитель `|`; суффикс `fscp-dm-v1` сохраняется (public conversation identity v1); смена деривации — отдельным решением;
7. **Idempotency pre-check (exact replay, D37):** после шагов 1–4 и аутентификации `senderUserUuid`, **до** проверки active-устройства отправителя (шаг 5), до `keyEpochId`/freshness и до проверки recipient completeness/pre-key состояния найти сохранённое сообщение по `(senderUserUuid, messageUuid)`. Если точные байты wire совпадают — вернуть сохранённый результат (idempotent replay), не проверять active-статус/epoch отправителя, retained `bundleRevision` set (§3.2) и freshness, не расходовать OPK, не создавать запись и не требовать re-sign; stored result возвращается и после eviction `bundleRevision`. Если `messageUuid` существует с другим wire — `409 messaging.e2e.wire.message_uuid_conflict`. Если записи нет — продолжить с шага 5, затем 5a/6/7a.
7a. Для **не-replay** send: `keyEpochId` == текущая primary epoch **отправителя**;
7b. Для **не-replay** send: `createdAt` в пределах ±5 минут от серверного времени; иначе `400` `messaging.e2e.wire.malformed_envelope`. Exact replay (шаг 7) freshness не проверяет: потерянный ack и retry сохранённого wire возвращают stored result (D37).
8. `recipients`: `1…FSCP_V2_MAX_RECIPIENTS = 32`; уникальные `(userUuid, deviceUuid)`; множество `userUuid` ⊆ `{sender, receiver}`; receiver присутствует; **все активные устройства receiver включены ровно один раз**; записи sender user — **все другие активные устройства отправителя в `keyEpochId` конверта** (устройства `locked`/`retired` epoch не включаются; self-device может отсутствовать); **если у отправителя есть `status = active` устройство с `keyEpochId != envelope.keyEpochId`, send отклоняется `409 messaging.e2e.wire.recipients_incomplete` (old-epoch devices must be revoked at rotation, §3.7)**; устройства получателя активны; **неполный/устаревший набор, включая approve нового active-устройства или inactive/revoked recipient device в списке, — `409 messaging.e2e.wire.recipients_incomplete`; клиент обязан перечитать devices, пересобрать `recipients` и подпись и отправить новый `messageUuid`, а не повторять тот же wire (D59/M15)**; malformed-структура (duplicates, foreign `userUuid`, unsorted, missing receiver) — `400 messaging.e2e.wire.malformed_envelope`; у sender ≤ 16 активных устройств на `keyEpochId` конверта, у receiver ≤ 16 активных на собственной текущей primary epoch (epoch каждого `recipientDeviceKeyId` совпадает с ней; §3.3); если `(senderDevices - 1) + receiverDevices > 32`, send отклоняется `400 messaging.e2e.wire.recipients_limit_exceeded` (self-copy не выбрасывается); массив идёт в canonical-порядке `(userUuid, deviceUuid)`, несортированный отклоняется;
8a. Для self-DM (`senderUserUuid == receiverUserUuid`) sending device MUST быть включён в `recipients` ровно один раз; self-copy exception не применяется, пустой `recipients` для self-DM отклоняется `malformed_envelope`.
9. каждый recipient: `recipientDeviceKeyId` соответствует устройству и его собственному epoch (epoch входит в `deviceKeyId`; `keyEpochId` конверта — epoch отправителя); `ratchetHeader.sessionIdBase64Url` 32 B; `ratchetHeader.dhPublic` 32 B; `0 ≤ pn/n ≤ 2^31-1` (целые, без `-0` и экспоненты);
10. `handshake` (если есть): `version == 2`; `handshake.sessionIdBase64Url` 32 B и равен `ratchetHeader.sessionIdBase64Url`; top-level `senderDeviceKeyBundle` валиден по §3.2 (обе подписи), `accountIdentity` совпадает с `KeyEpochPublicIdentity`, `oneTimePreKeys == []`; `handshake.recipientDeviceKeyId == recipient.recipientDeviceKeyId`; `recipientSignedPreKeyId`/`recipientOneTimePreKeyId` принадлежат получателю; `ephemeralPublicKey` 32 B; `kemCiphertext` 1088 B; one-time pre-key в состоянии `reserved` (lease owner) с `expiresAt > server now` **или** `consumed` с `consumedSenderDeviceUuid == senderDeviceUuid` и `consumedSessionId == handshake.sessionIdBase64Url`; `available`/`discarded`, истёкший `reserved`, чужой lease и `consumed` с другим sender/session отклоняются (`prekey_lease_expired` для истёкшего lease); на этом шаге состояние не меняется; если `handshake` нет у этого recipient — bundle для него не требуется; top-level `senderDeviceKeyBundle` не `null`, если хотя бы один `handshake` не `null` (§6.1); поле всегда присутствует. Handshake допускается в любом сообщении сессии до ack (D31); сервер не требует «только первое сообщение».
11. body ciphertext 16 B…`FSCP_V2_MAX_BODY_CIPHER_BYTES = 65536`; body nonce 24 B; `aead.name == "xchacha20-poly1305"`;
12. каждый recipient: `keyAead.nonce` 24 B; `wrappedBodyKey == 48 B` (32-byte `bodyKey` + 16-byte tag); `aead.name == "xchacha20-poly1305"`;
13. `senderSigningPublicKey` — Ed25519 32 B + ML-DSA-65 1952 B; registry — авторитетен: active-запись `senderDeviceUuid` обязательна (шаг 5), `senderDeviceKeyId` выводится из этой записи (`deviceKeyId`) и в wire не передаётся; ключи обязаны совпасть с ней, top-level `senderDeviceKeyBundle` (если не `null`) — совпасть с registry по security-полям §3.2; `accountIdentity.ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` обязаны совпасть с registry/`KeyEpochPublicIdentity` (D54); `bundleRevision` равен stored или одному из retained previous revisions (§3.2; проверка только для первого acceptance wire без stored-записи), иначе `400 messaging.e2e.wire.malformed_envelope`; stored exact replay (шаг 7) retained set не перепроверяет; сравнение исключает `oneTimePreKeys` и `previewKey`; `bundleRevision` обязателен для retained-set check; `deviceSignature`/`accountIdentity.signature` не сравниваются — они пересчитаны над пустым пулом; поля envelope (`userUuid`/`deviceUuid`/`keyEpochId`/`senderSigningPublicKey`) обязаны совпасть; отсутствие registry-записи отклоняется на шаге 5; client-side TOFU §6.4/§6.5 не применяется на сервере; `senderSignature` — Ed25519 64 B + ML-DSA-65 3309 B;
14. `verify_envelope_signature_v2` — обе подписи; без расшифровки;
15. `frankTagBase64Url` — `null` или 32 B; если franking обязателен, `null` отклоняется;
16. Для не-replay send, после успешных шагов 1–15 и записи сообщения: если `recipientOneTimePreKeyId != null` и state `reserved`, `reserved → consumed` с `consumedSenderDeviceUuid`/`consumedSessionId` в той же транзакции; если state `consumed` с тем же sender/session — no-op; если `consumed` другим sender/session — send отклоняется, запись не создаётся; ошибка любого шага или записи не расходует pre-key.
16a. **Повторный send:** exact replay обрабатывается в 7 (тот же результат, без проверки freshness/расхода OPK); запрос с тем же `messageUuid` и другим телом — `409` `messaging.e2e.wire.message_uuid_conflict`; потерянный response не создаёт duplicate. Клиент обязан сохранить точный wire (включая hedged ML-DSA-подпись) до ack; повторная сборка/подпись — новый send с новым `messageUuid`. Stored exact replay валиден независимо от retained `bundleRevision` set: после eviction сохранённый wire возвращает stored result; новый send (другой wire) требует новый `messageUuid`.

Порядок и строки ошибок фиксируются golden `fscp_v2_wire_validator_v1`. Сервер не логирует ciphertext целиком.

**Client-side identity/approval notes (ADR-30):** §7 и wire-валидация не меняются; first-contact TOFU и авто-фиксация anchor `(senderUserUuid, keyEpochId)` выполняются на клиенте (§6.4/§6.5/D54) без UI-баннера, rebind остаётся key-change warning; auto-approve consent отключён (D74), ручное доверие — Auth/D73; серверная последовательность §7 не меняется.

**Pre-key lease request (§3.3/D63).** `GET .../epochs/{keyEpochId}/devices/{deviceId}/pre-key` carries `{ recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId, idempotencyKey }`; server requires all fields, resolves the same active device/epoch and `deviceKeyId`, and rejects missing/mismatched/unknown/invalid with `400 messaging.e2e.devices.prekey_lease_request_invalid`, no OPK reserved and no state transition; same `idempotencyKey` returns the same lease/OPK. The requested `deviceKeyId` is the trust anchor for §4 step 0.

**Лимиты:**

| Объект | Лимит |
| --- | --- |
| Текст до шифрования | 20 KiB |
| Body ciphertext | 64 KiB |
| Один recipient entry | 24 KiB |
| Recipients | 32 |
| Активных устройств на `(userUuid, keyEpochId)` | 16 |
| `UserDeviceKey` bundle | 128 KiB |
| One-time pre-keys в bundle | 48 |
| Wire string | 300 000 chars |
| Inner JSON | 220 000 B |
| Backup v2 (outer record) | `FSCP_V2_MAX_BACKUP_BYTES = 12 MiB` |
| Backup v2 plaintext (all epochs) | `FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES = 8 MiB` |
| Backup v2 one epoch | `FSCP_V2_MAX_BACKUP_EPOCH_BYTES = 4 MiB` |
| Backup session `ratchetStateBase64Url` (encoded) | `FSCP_V2_MAX_SESSION_STATE_BYTES = 96 KiB` |
| Sessions per epoch | `FSCP_V2_MAX_SESSIONS_PER_EPOCH = 256` |
| D2D recovery plaintext one epoch | `FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES = 2 MiB` |

При конфликте лимитов побеждает более строгий (`wire string`/`inner JSON`); per-recipient 24 KiB — проверка одной записи, а не сумма. Сумма `senderDeviceKeyBundle` + body ciphertext + все `recipients[]` + signature должна укладываться в `FSCP_V2_MAX_INNER_BYTES`; при превышении — `400 messaging.e2e.wire.envelope_too_large`. Worst-case: `senderDeviceKeyBundle` — active-вариант с пустым `oneTimePreKeys` (~18 KiB, не 128 KiB published bundle) + body ciphertext 64 KiB + 31 recipient entry может превышать `FSCP_V2_MAX_INNER_BYTES`; такой send отклоняется `envelope_too_large`; self-copy не выбрасывается; клиент укладывается в бюджет, сокращая body, а не recipients; published `UserDeviceKey` 128 KiB в конверт не входит (§3.2/§6.1).

**Limit basis (D56/D62/D65).** Если не указано иное, лимиты измеряются в canonical JSON UTF-8 bytes соответствующего объекта **до** base64url/AEAD: `Текст до шифрования` — padded plaintext bytes (§6.2); `Body ciphertext` — decoded `ciphertextBase64Url` bytes (включая 16-byte tag); `Один recipient entry`/`UserDeviceKey bundle` — canonical JSON bytes записи/bundle; `wire string` — символы строки; `inner JSON` — decoded bytes. **Исключение:** backup session limit — длина **encoded** строки `ratchetStateBase64Url` (base64url chars = bytes); см. §10.1. `Backup v2` — canonical JSON bytes **outer** `UserE2EKeyBackup`/`UserE2ERecoveryBackup` (включая `ciphertextBase64Url`), server-enforced (`12 MiB`); plaintext всех epochs — `8 MiB`, один epoch — `4 MiB`, sessions/epoch — `256` (client-enforced, §10.1); D2D envelope — `FSCP_V2_MAX_D2D_ENVELOPE_BYTES = 4 MiB`, D2D plaintext одного epoch — `FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES = 2 MiB` (§10.4/D65). Boundary-vector — `fscp_v2_limits_basis`.

---

## 8. Canonical encoding и AAD

- canonical JSON: ключи объектов сортируются по UTF-16 code unit; массивы сохраняют порядок;
- UTF-8 без BOM; base64url без padding; даты — RFC 3339 UTC ровно с тремя знаками после секунд и `Z`: `YYYY-MM-DDTHH:MM:SS.sssZ` (пример `2026-11-27T12:34:56.789Z`); другие формы отклоняются; UUID lowercase; `messageUuid`/`messageKeyId` — UUIDv7; `deviceKeyId`/`senderKeyId`/`conversationUuid` — UUIDv5 по указанным namespace/строкам; остальные UUID — UUIDv4;
- `recipients` сортируется до подписи;
- числа — только целые JSON (`pn`, `n`, `iteration`, `revision`, `sendN`, `recvN`): без дробной части, экспоненты и `-0`; строки не нормализуются (NFC не выполняется);
- строки: JSON escaping по RFC 8785 §3.2.2.2 — кавычка и обратная косая черта экранируются; control chars `U+0000…U+001F` — `\u00xx` lowercase hex; `/` не экранируется; non-ASCII — UTF-8 без `\u` escapes; escaped surrogate code units (`\uD800…\uDFFF`) не эмитятся, non-BMP — UTF-8, unpaired surrogates — reject;
- длины: Argon2id salt 16 B, output 32 B, version `0x13`; HKDF salt в D2D/organizer/preview — 32 B; AEAD nonce — 24 B; все ключи/nonces/tags — base64url без padding;
- неизвестные поля в strict mode — ошибка; дубликаты ключей — ошибка; strict применяется к signed envelopes/backup/DTO; organizer plaintext §13 — forward-compat: неизвестные поля/kind игнорируются;
- подпись покрывает canonical-форму; новые имплементации не нормализуют числа/строки.
- presence: `accountIdentity` отсутствует в pending bundle (не `null`); `replyTo` отсутствует, если ответа нет; `senderDeviceKeyBundle` всегда присутствует (`null` без handshake); `frankTagBase64Url` — `null` при отсутствии; `previewKey` — объект или `null`; `bundleRevision` — integer. Другие `null`-подстановки вместо отсутствующих объектов запрещены.

AAD-домены FCS-2:

```text
flora.messaging.message.v2
flora.messaging.recipient-key-envelope.v2
flora.messaging.group-message.v2
flora.messaging.chat-organizer.v2
flora.messaging.chat-organizer-key-envelope.v2
flora.messaging.device-to-device-recovery.v2
flora.messaging.key-backup.v2
flora.messaging.recovery-backup.v2
flora.notifications.message-preview.v2
flora.fscp.franking-wrap.v2
```

KDF/preimage-домены FCS-2 (не AAD):

```text
flora.fscp.v2.pqxdh
flora.fscp.v2.session-id
flora.fscp.v2.root
flora.fscp.v2.ratchet
flora.fscp.v2.safety-number
flora.fscp.franking.v2
```

Signature-домены FCS-2 (не AAD):

```text
flora.fscp.v2.device-key-bundle
flora.fscp.v2.account-device-binding
flora.messaging.envelope-signature.v2
flora.messaging.group-envelope-signature.v2
flora.messaging.chat-organizer-signature.v2
flora.notifications.message-preview-signature.v2
flora.messaging.device-approve.v2
flora.messaging.device-to-device-recovery-signature.v2
flora.messaging.unlock-complete.v2
flora.fscp.franking-receipt.v2
```

Доменная строка — точный UTF-8 литерал из раздела; переносы строк и отступы code-блока — форматирование, не часть строки. Если раздел показывает ` | ` (пробел, `|`, пробел), это литерал; если показывает `|` (safety-number §9), это тоже литерал. Ключи/nonces/tags — base64url без padding; UUID — lowercase; даты — `YYYY-MM-DDTHH:MM:SS.sssZ`; целые — decimal без ведущих нулей и `-0`. Новые имплементации не нормализуют разделители/строки.

**Signature preimage.** Для canonical-JSON signature-доменов preimage = `UTF8(domain + " | " + canonicalJson(объект без поля подписи))`. Исключения: `device-approve.v2` — payload §3.4; `unlock-complete.v2` — pipe-payload §10.3; `franking-receipt.v2` — `receiptPayload` §15; эти payload уже содержат домен и не получают второй префикс. Для device bundle исключается только `deviceSignature`/`accountIdentity.signature`; `accountIdentity` public keys остаются в preimage (§3.2). Правило применяется к §3.2/§6.4/§10.3/§10.4/§12.2/§13/§14/§15.

Подписываемый объект для каждого домена — `canonicalJson(объект без поля подписи)`:

- DM — `MessageEnvelopeV2` без `senderSignature` (§6.4);
- group — `GroupEnvelopeV2` без `senderSignature`;
- organizer — `OrganizerEnvelopeV2` без `senderSignature`;
- preview — `NotificationPreviewV2` без `senderSignature`;
- approve — payload `flora.messaging.device-approve.v2` (§3.4);
- device bundle — `UserDeviceKey` без `deviceSignature`; `accountIdentity`, если присутствует, входит только полями `ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` (без `signature`); обе подписи (`deviceSignature`, `accountIdentity.signature`) используют этот preimage (§3.2);
- D2D recovery — `DeviceToDeviceRecoveryEnvelopeV2` без `sourceDeviceSignature` (§10.4);
- franking receipt — `FrankReceiptV2` без `serverSignature` (§15).

---

## 9. Safety number v2

**Входы:** `conversationUuid`, обе identity-пары участников: `(userUuid, keyEpochId, Ed25519 public key, ML-DSA-65 public key)`. `keyEpochId` — epoch identity, используемая в этой 1:1 сессии (для текущих сообщений — primary epoch соответствующего участника); epochs могут различаться.

**Preimage (UTF-8, без BOM), D23/D36:**

```text
flora.fscp.v2.safety-number|<conversationUuid>|<userUuidLow>|<keyEpochIdLow>|<edLowB64u>|<mlDsaLowB64u>|<userUuidHigh>|<keyEpochIdHigh>|<edHighB64u>|<mlDsaHighB64u>
```

Сортировка identities — по Ed25519 public key memcmp; при равенстве — по ML-DSA public key memcmp. `userUuid`/`keyEpochId` перемещаются вместе с ключами своей identity; ML-DSA public key берётся из той же identity. Выход — lowercase hex `SHA-512(preimage)`, 128 символов. Обе стороны вычисляют одинаковый номер при разных epoch; сравнение по одной epoch запрещено.

Safety number v1 (`SHA-256`, 64 hex) не принимается для v2. Смена account identity/epoch сбрасывает verified state.

---

## 10. Key backup и recovery v2

### 10.1. UserE2EKeyBackup v2

```json
{
  "version": 2,
  "backupFormatVersion": 2,
  "backupRevision": 1,
  "backupKeyId": "uuid",
  "userUuid": "uuid",
  "primaryKeyEpochId": "uuid",
  "epochSetRevision": 1,
  "epochSetHashBase64Url": "...",
  "kdf": {
    "name": "argon2id",
    "memoryKiB": 65536,
    "iterations": 3,
    "parallelism": 1,
    "saltBase64Url": "..."
  },
  "aead": {
    "name": "xchacha20-poly1305",
    "nonceBase64Url": "..."
  },
  "ciphertextBase64Url": "...",
  "createdAt": "utc",
  "updatedAt": "utc"
}
```

AEAD plaintext:

```json
{
  "primaryKeyEpochId": "uuid",
  "keyEpochs": [
    {
      "keyEpochId": "uuid",
      "status": "active|locked|recovered|retired",
      "rootKeyBase64Url": "...",
      "accountIdentityEd25519PrivateKeyBase64Url": "...",
      "accountIdentityMlDsa65PrivateKeyBase64Url": "...",
      "accountIdentityEd25519PublicKeyBase64Url": "...",
      "accountIdentityMlDsa65PublicKeyBase64Url": "...",
      "conversationSessions": [
        {
          "ownDeviceUuid": "uuid",
          "conversationUuid": "uuid",
          "peerUserUuid": "uuid",
          "peerDeviceUuid": "uuid",
          "sessionIdBase64Url": "...",
          "initiatorDeviceUuid": "uuid",
          "initiatorKeyEpochId": "uuid",
          "responderKeyEpochId": "uuid",
          "ratchetStateBase64Url": "..."
        }
      ]
    }
  ]
}
```

AAD:

```text
flora.messaging.key-backup.v2 | userUuid | backupRevision | backupKeyId | primaryKeyEpochId | epochSetRevision | epochSetHashBase64Url | kdf.name | kdf.memoryKiB | kdf.iterations | kdf.parallelism | kdf.saltBase64Url | aead.name
```

KDF minimums: клиент обязан использовать `name = "argon2id"`, `memoryKiB ≥ 65536`, `iterations ≥ 3`, `parallelism ≥ 1`, salt 16 B, output 32 B; сервер отклоняет backup с меньшими значениями (`400` `messaging.e2e.key_backup.kdf_not_allowed`); клиент отклоняет полученный backup с меньшими значениями до decrypt.

**KDF input (v2).** `backupKey = Argon2id(password = UTF8(backup passphrase), salt = kdf.salt, memoryKiB, iterations, parallelism, output = 32 B, version = 0x13)`; input bytes — exact UTF-8, без Unicode-нормализации; отдельный prefix в password не добавляется, domain separation задаётся AAD-строкой выше. **D40 (superseded by D72, 2026-12-17):** backup passphrase — user-held; original D40 required a client-only random passphrase never sent to Auth/backend and stated that the account password and Auth password hash must not open the backup. **D72:** the account password is the backup passphrase for new records — `backupKey` is derived locally from the user-entered account password (never from the Auth password hash); the password is transmitted only to endpoints that already verify it (login / reset) or in explicit bridge v12 commands (`bootstrapEpochWithPassword`, `restoreKeyBackup`, `rotateKeyBackupPassphrase`), is never stored in plaintext or logged/returned in events, and a password change re-seals the server backup to the new password. A reset without the old password leaves the old ciphertext unreadable (history loss unless recovery phrase/trusted device restores it); a legacy random-passphrase record remains readable only with that passphrase/recovery/trusted device. Клиент отклоняет backup, если `kdf.name != "argon2id"` или `aead.name != "xchacha20-poly1305"`, до decrypt; AAD включает эти metadata.

**Backup coverage v2 (D11/U1/D58):** backup содержит root key, account identity private keys и 1:1 `conversationSessions`. Device signing/signed-pre-key/one-time-pre-key private halves и device-bound pre-key material **не входят**: входящие сообщения, адресованные потерянному устройству и ещё не связанные с сохранённым session state, после recovery не расшифровываются (accepted data-loss D58, [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3.1). Group sender keys **не входят и не восстанавливаются** (групповые чаты вне production; восстановление не предусмотрено). Organizer state не входит в backup: recovered device получает его пере-обёрткой §13 от другого active device; если другого нет — organizer теряется (accepted data-loss, [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3.1).

`epochSetHashBase64Url = b64u(SHA-256(UTF8(canonicalJson({ schema: "flora.epoch-set-commitment.v2", primaryKeyEpochId, keyEpochs: [{ keyEpochId, status, accountIdentityEd25519PublicKeyBase64Url, accountIdentityMlDsa65PublicKeyBase64Url }] }))))`; `keyEpochs` сортируется по `keyEpochId` (lowercase) до `canonicalJson`; client проверяет hash после decrypt; сервер хранит opaque. Внешние `backupRevision`/`backupKeyId`/`epochSetRevision` связаны AAD §10.1; v1-commitment с `schema`/`primaryKeyEpochId` — historical.

**CAS.** Сервер принимает `PUT .../key-backup` только при `backupRevision == stored + 1` (первый backup — `1`); иначе `409 messaging.e2e.key_backup.revision_conflict` (rev ниже watermark — отдельный код §10.3). Проигравший клиент перечитывает backup и выполняет merge; silent overwrite запрещён.

`ratchetStateBase64Url = b64u(UTF8(canonicalJson(state)))`, state:

```json
{
  "version": 2,
  "sessionIdBase64Url": "...",
  "initiatorDeviceUuid": "uuid",
  "initiatorKeyEpochId": "uuid",
  "responderKeyEpochId": "uuid",
  "rootKey": "b64u32",
  "dhSelfPrivate": "b64u32",
  "dhSelfPublic": "b64u32",
  "dhPeerPublic": "b64u32|null",
  "sendChainKey": "b64u32|null",
  "recvChainKey": "b64u32|null",
  "sendN": 0,
  "recvN": 0,
  "pn": 0,
  "skipped": [
    { "dhPublic": "b64u32", "n": 0, "messageKey": "b64u32" }
  ]
}
```

`skipped` ≤ `FSCP_V2_MAX_SKIPPED_KEYS = 512`; один session ≤ `FSCP_V2_MAX_SESSION_STATE_BYTES = 98304` **encoded** `ratchetStateBase64Url` bytes (decoded ≤ 72 KiB; D56/D60/D62); sessions/epoch ≤ `FSCP_V2_MAX_SESSIONS_PER_EPOCH = 256`; `b64u32` — 32-byte base64url без padding.

Ключ сессии — `(conversationUuid, ownDeviceUuid, peerUserUuid, peerDeviceUuid, sessionId)` (§5.4); `keyEpochId` не входит в общий ключ. Каждая запись `conversationSessions` хранит `initiatorKeyEpochId`/`responderKeyEpochId`, чтобы peer-initiated сессия восстанавливалась независимо от epoch каждого участника; родительский `keyEpochId` группы `keyEpochs[]` — epoch локального пользователя, под которым запись лежит в backup (для locally-initiated сессии `initiatorKeyEpochId` совпадает с ним, для peer-initiated — `responderKeyEpochId`). Backup user-level: устройство при записи сохраняет чужие `ownDeviceUuid`-записи без изменений и обновляет только свои; конфликт `backupRevision` разрешается CAS, проигравший перечитывает и сливает. Recovered device импортирует все записи: сессии своего `ownDeviceUuid` — для отправки, сессии прежних устройств — только для расшифровки адресованных им entries; outgoing-сессия без собственной записи создаётся новым handshake.

**Merge and limits (D44/D56/D62/D66).** Победитель CAS перечитывает backup и сливает: чужие `ownDeviceUuid`-sessions копируются byte-equal, обновляются только свои; `keyEpochs[]` — union по `keyEpochId`, для duplicate epoch `rootKey`/identity public+private keys/status должны быть byte-equal, иначе `409 messaging.e2e.key_backup.merge_conflict` и запись не создаётся; `primaryKeyEpochId` — только текущая/авторизованная primary (§3.5/§3.6/§3.7), иначе `409 messaging.e2e.key_backup.epoch_mismatch`; Если union изменил `keyEpochs`/`primaryKeyEpochId`, `epochSetRevision` увеличивается на 1 и `epochSetHashBase64Url` пересчитывается по union; session-only merge (epoch set/hash не менялись) сохраняет `epochSetRevision`/hash; новый epoch может добавить только устройство, создавшее его через `POST epochs`/§3.7, остальные копируют. Limits (D62): backup ≤ `FSCP_V2_MAX_BACKUP_BYTES` (12 MiB, canonical JSON outer record), plaintext всех epochs ≤ `FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES` (8 MiB), epoch ≤ `FSCP_V2_MAX_BACKUP_EPOCH_BYTES` (4 MiB, canonical JSON `keyEpochs[]` element включая base64-поля), session ≤ `FSCP_V2_MAX_SESSION_STATE_BYTES` (96 KiB encoded `ratchetStateBase64Url`), sessions/epoch ≤ `FSCP_V2_MAX_SESSIONS_PER_EPOCH` (256). **Boundary policy (D62/D66):** client checks after merge; if over, it prunes its own oldest `skipped` entries first (best-effort; accepted residual — already-skipped out-of-order messages may become undecryptable). It auto-prunes an own session only when it is fully unused: `sendN == 0`, `recvN == 0`, empty `skipped` and no locally recorded sent messages referencing the session; such sessions are pruned oldest first; foreign `ownDeviceUuid` sessions are never pruned. A session with `sendN > 0`, `recvN > 0`, non-empty `skipped` or locally recorded sent messages may still be awaiting replies and is never auto-pruned: deleting it requires explicit user confirmation with a visible data-loss warning (future replies to already-sent messages may become undecryptable), recorded as a user action. If the user declines or no candidates remain — `413 messaging.e2e.key_backup.too_large`, no write, user warning; no silent eviction.

Сервер хранит монотонные `lastBackupRevision`/`lastRecoveryRevision` (watermark) **для v2 primary epoch** и обновляет их атомарно с backup; legacy v1-строки и их revisions не участвуют; первый v2 backup/recovery revision — `1`; `GET` возвращает watermark. Клиент хранит наибольшие `backupRevision`/`recoveryRevision`/`epochSetRevision` в sealed vault/native secure storage (D22); backup с меньшим revision отклоняется. Fresh install принимает только backup с `backupRevision >= watermark` и `primaryKeyEpochId == current primary epoch`; иначе — `messaging.e2e.key_backup.revision_below_watermark`, backup не применяется, клиент показывает security warning и не перезаписывает сервер. Watermark — defense-in-depth, не trust anchor: полностью malicious server может откатить и watermark; residual принят D26 (E2E не гарантирует availability; key transparency — v2.1). Клиент не перезаписывает backup с большим revision без явного merge.

### 10.2. UserE2ERecoveryBackup v2

```json
{
  "version": 2,
  "recoveryFormatVersion": 2,
  "recoveryRevision": 1,
  "recoveryKeyId": "uuid",
  "userUuid": "uuid",
  "primaryKeyEpochId": "uuid",
  "epochSetRevision": 1,
  "epochSetHashBase64Url": "...",
  "wordlist": { "id": "flora-recovery-en-v2", "wordsCount": 24 },
  "kdf": {
    "name": "argon2id",
    "memoryKiB": 65536,
    "iterations": 4,
    "parallelism": 1,
    "saltBase64Url": "..."
  },
  "aead": {
    "name": "xchacha20-poly1305",
    "nonceBase64Url": "..."
  },
  "ciphertextBase64Url": "...",
  "createdAt": "utc",
  "updatedAt": "utc",
  "usedAt": "utc|null"
}
```

AEAD plaintext — тот же объект, что §10.1: `{ primaryKeyEpochId, keyEpochs: [...] }`; поля и scoping идентичны; recovery backup не добавляет полей.

- 24 слова = 256-битная entropy + 8-битный checksum SHA-256; wordlist — BIP39 English, 2048 слов, id `flora-recovery-en-v2`; данные English BIP39 wordlist (asset `recovery_wordlist_en`, version-neutral; v1-модуль переименовывается в `FCS2-3b-2`). RU wordlist `flora-recovery-ru-v2` не вводится (D10). v2 допускает только `flora-recovery-en-v2`; неизвестный `wordlist.id`/`wordsCount` — reject до decrypt.
- **Record model (D33).** v2 хранит **один current `UserE2ERecoveryBackup`** на пользователя. `recoveryKeyId` идентифицирует current record; rotation создаёт новый `recoveryKeyId` и заменяет current record, требуя `recoveryRevision == stored + 1`; старые v2 `recoveryKeyId` после ротации не обслуживаются (`404`). Legacy v1 records остаются opaque, не читаются и не возвращаются v2 API; multiple epochs — внутри одного record.
- Нормализация recovery-фразы: trim → lowercase → NFC → collapse whitespace (как v1 `normalizeRecoveryPhrase`); UTF-8; 24 слова; BIP39 checksum проверяется клиентом; backup passphrase (пароль аккаунта, D72) — UTF-8 без Unicode-нормализации. 24-словную recovery-фразу сервер не видит; пароль аккаунта как backup passphrase обрабатывается Auth-проверкой учетных данных и не хранится в открытом виде, не логируется и не входит в backup-запись.
- AAD: `flora.messaging.recovery-backup.v2 | userUuid | recoveryRevision | recoveryKeyId | primaryKeyEpochId | epochSetRevision | epochSetHashBase64Url | wordlist.id | wordlist.wordsCount | kdf.name | kdf.memoryKiB | kdf.iterations | kdf.parallelism | kdf.saltBase64Url | aead.name`; `keyEpochs` сортируется по `keyEpochId` так же, как §10.1.
- Recovery KDF: `Argon2id` 64 MiB / 4 / 1; клиент и сервер отклоняют `memoryKiB < 65536`, `iterations < 4`, `parallelism < 1`; серверный код — `messaging.e2e.recovery_backup.kdf_not_allowed`.
- **Recovery KDF input (v2).** `recoveryKey = Argon2id(password = UTF8(normalized recovery phrase), salt = kdf.salt, memoryKiB, iterations, parallelism, output = 32 B, version = 0x13)`; normalization — выше (trim → lowercase → NFC → collapse whitespace); input bytes — UTF-8; domain separation — AAD выше. Клиент отклоняет non-argon2id/non-xchacha metadata до decrypt.
- Сервер хранит `lastRecoveryRevision` (v2 primary-epoch watermark; D35); `GET recovery-backup` возвращает watermark; fresh install принимает только `recoveryRevision >= watermark` **и `primaryKeyEpochId == current primary epoch`**, иначе `messaging.e2e.recovery_backup.revision_below_watermark`/`messaging.e2e.recovery_backup.epoch_mismatch`; residual D26.
- **CAS:** `PUT .../recovery-backup` принимается только при `recoveryRevision == stored + 1`; иначе `409 messaging.e2e.recovery_backup.revision_conflict`.
- v1 backup (12 слов, `version:1`) **не читается**; UI показывает `Не удалось расшифровать`. v1 recovery phrase не принимается.
- Backup v2 limit — `FSCP_V2_MAX_BACKUP_BYTES` (12 MiB, canonical JSON outer record); plaintext всех epochs ≤ `FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES` (8 MiB); per epoch ≤ `FSCP_V2_MAX_BACKUP_EPOCH_BYTES` (4 MiB, canonical JSON epoch включая base64-поля); conversation session ≤ `FSCP_V2_MAX_SESSION_STATE_BYTES` (96 KiB encoded `ratchetStateBase64Url`); sessions/epoch ≤ 256; boundary/prune policy — §10.1/D62.

### 10.3. Server

Сервер принимает только `version: 2`/`backupFormatVersion: 2`/`recoveryFormatVersion: 2`, проверяет KDF metadata (минимумы §10.1/§10.2; `kdf.name == "argon2id"`, `aead.name == "xchacha20-poly1305"`), размеры и AAD-поля (включая KDF/AEAD metadata); не хранит recovery verifier. **Password-backed backup (D72):** сервер по-прежнему хранит только ciphertext; пароль аккаунта (пользовательский ввод) не сохраняется в Messaging, не логируется и не возвращается в ответах; ротация passphrase выполняется клиентом (`fscp.v2.rotateKeyBackupPassphrase` → `PUT .../key-backup`) после смены пароля. **Recovery record (D33):** v2 хранит один current `UserE2ERecoveryBackup`; `GET .../recovery-backups` возвращает максимум один v2 record; legacy v1 records скрыты и не читаются; `PUT .../recovery-backup` с новым `recoveryKeyId` — rotation current record и требует `recoveryRevision == stored + 1`; старый v2 `recoveryKeyId` после rotation — `404`; `lastRecoveryRevision` — v2 primary-epoch watermark (D35). `GET .../key-backup`/`GET .../recovery-backup/{id}` возвращают сохранённый opaque-объект без расшифровки и без пересборки. `PUT .../key-backup` v1 отклоняется `400` `messaging.e2e.key_backup.unsupported_version`; v1 `PUT .../recovery-backup` — `400` `messaging.e2e.recovery_backup.unsupported_version`; KDF ниже минимума — `400` `messaging.e2e.key_backup.kdf_not_allowed`/`messaging.e2e.recovery_backup.kdf_not_allowed`. Сервер обновляет `lastBackupRevision`/`lastRecoveryRevision` (watermark) атомарно; `PUT`/`unlock-complete`/`POST epochs` с revision ниже watermark → `409` `messaging.e2e.key_backup.revision_below_watermark` (recovery analogous); non-sequential revision → `409` `messaging.e2e.key_backup.revision_conflict`/`messaging.e2e.recovery_backup.revision_conflict` (§10.1/§10.2 CAS).

**PUT key-backup v2 (D45).** Body `{ keyBackup, epochSetManifest }`; `epochSetManifest = { primaryKeyEpochId, epochSetRevision, keyEpochs: [{ keyEpochId, status, accountIdentityEd25519PublicKeyBase64Url, accountIdentityMlDsa65PublicKeyBase64Url }] }`, sorted by `keyEpochId`; manifest обязан покрывать все `keyEpochId`, которые клиент положил в plaintext; сервер проверяет equality `primaryKeyEpochId`/`epochSetRevision` с `keyBackup`, sorted/unique `keyEpochId`, self-consistency и пересчитывает `epochSetHashBase64Url` из `{ schema: "flora.epoch-set-commitment.v2", primaryKeyEpochId, keyEpochs }` с точными именами полей §10.1, требует byte-equality с `keyBackup.epochSetHashBase64Url`; mismatch → `409 messaging.e2e.key_backup.manifest_mismatch`, без записи; покрытие encrypted plaintext сервер проверить не может — клиент после decrypt пересчитывает `epochSetHash` из **всех** `keyEpochs` plaintext и сравнивает с manifest/outer, пропущенная/лишняя epoch — reject `manifest_mismatch`; если `epochSetRevision` увеличился, а `epochSetHashBase64Url` не изменился — `409 manifest_mismatch` (cosmetic bump запрещён); сервер атомарно upsert-ит `KeyEpochPublicIdentity`, конфликт любой половины → `409 messaging.e2e.key_backup.identity_conflict`; `primaryKeyEpochId` обязан совпадать с сохранённой current primary, иначе `409 messaging.e2e.key_backup.epoch_mismatch`; новый primary — только `POST epochs`/§3.7; watermark — per v2 primary; revision нового epoch — `1`; silent overwrite запрещён.

**v2 `unlock-complete` (recovery/merge).** Canonical payload v2:

```text
flora.messaging.unlock-complete.v2 | userUuid | resetRequestId | challengeId | backupKeyId |
backupRevision | primaryKeyEpochId | epochSetRevision | epochSetHashBase64Url | recoveredKeyEpochIds_sorted |
epochIdentityPublicKeysHashBase64Url | newDeviceKeyBundleHashBase64Url
```

Сервер сверяет outer `keyBackup.backupKeyId`/`backupRevision`/`primaryKeyEpochId`/`epochSetRevision`/`epochSetHashBase64Url` с полями signed payload; mismatch — `409 messaging.e2e.key_backup.epoch_mismatch`/`manifest_mismatch`; запись не создаётся.

`recoveredKeyEpochIds_sorted` — lowercase UUIDs, sorted lexicographically, joined by `,` without spaces; `epochIdentityPublicKeys`/`epochUnlockSignatures` — sorted by `keyEpochId`; no other separator is accepted (D46).

`epochIdentityPublicKeysHashBase64Url = b64u(SHA-256(UTF8(canonicalJson({ schema: "flora.unlock-identity-keys.v2", keys: epochIdentityPublicKeys[] }))))`; `keys` сортируется по `keyEpochId`, элементы — ровно `{ keyEpochId, epochAccountIdentityPublicKeyBase64Url, epochAccountIdentityMlDsa65PublicKeyBase64Url }`. `newDeviceKeyBundleHashBase64Url = b64u(SHA-256(UTF8(canonicalJson(newDeviceKeyBundle))))`. Обе подписи каждой epoch — над UTF-8 этой строки (payload уже содержит домен, второй префикс не добавляется); сервер проверяет, что hashes соответствуют переданным `epochIdentityPublicKeys`/`newDeviceKeyBundle`. Для v2:

- `epochIdentityPublicKeys[]` — `{ keyEpochId, epochAccountIdentityPublicKeyBase64Url, epochAccountIdentityMlDsa65PublicKeyBase64Url }`, sorted by `keyEpochId`, one per `recoveredKeyEpochIds`; both halves required.
- `epochUnlockSignatures[]` — `{ keyEpochId, ed25519Base64Url, mlDsa65Base64Url }`, sorted by `keyEpochId`, one per `recoveredKeyEpochIds`; both signatures over the same canonical payload; v1 field `signatureBase64Url` in v2 is not accepted.
- `newDeviceKeyId` and `newDeviceKeyBundle` — full v2 active bundle; v1 `newDeviceSigningPublicKeyBase64Url`/`newDeviceAgreementPublicKeyBase64Url` in v2 are not accepted.
- `keyBackup` — v2 `UserE2EKeyBackup` (`version: 2`).

Сервер проверяет обе подписи, byte-equality обеих половин identity с `KeyEpochPublicIdentity`; **first-recovery rule:** если строки `(userUuid, keyEpochId)` ещё нет (первое восстановление после reset), сервер принимает переданные обе половины identity при валидных подписях и атомарно создаёт строку; повтор — byte-equality, конфликт — `409`. Синхронность множеств `recoveredKeyEpochIds`/`epochIdentityPublicKeys`/`epochUnlockSignatures` и атомарная запись backup + identity index обязательны. Точные DTO/поля — `FCS2-3a-1`.

### 10.4. DeviceToDeviceRecoveryEnvelope v2 (trusted-device recovery)

```json
{
  "version": 2,
  "recoveryRequestId": "uuid",
  "userUuid": "uuid",
  "sourceDeviceUuid": "uuid",
  "targetDeviceUuid": "uuid",
  "targetDeviceKeyId": "uuid",
  "transferredKeyEpochIds": ["uuid"],
  "subsetKeyEpochIds": ["uuid"],
  "subsetIndex": 0,
  "subsetCount": 1,
  "ephemeralPublicKeyBase64Url": "...",
  "kemCiphertextBase64Url": "...",
  "saltBase64Url": "...",
  "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
  "ciphertextBase64Url": "...",
  "sourceSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
  "sourceDeviceSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
}
```

- `targetDeviceKeyId` — `deviceKeyId` target-устройства из `UserDeviceKey` v2 (замена v1 `targetAgreementPublicKeyId`). `transferredKeyEpochIds` — полный набор epoch сессии (≤ 64, sorted, unique); `subsetKeyEpochIds` — epoch этого envelope (non-empty, sorted, unique, subset of full set); `subsetIndex`/`subsetCount` — 0-based индекс и общее число subsets (`subsetIndex < subsetCount`, `subsetCount ≥ 1`); все subset одного `recoveryRequestId` имеют одинаковые `transferredKeyEpochIds`/`subsetCount`, непересекающиеся `subsetKeyEpochIds`, union = full set.
- Wrap: `ss = X25519(ephemeral, target.identityDhPublicKey)`, `(ss_kem, ct) = ML-KEM-768.Encaps(target.signedPreKeyMlKemPublicKey)`, `wrapKey = HKDF-SHA-256(salt 32 B, ss || ss_kem, info=AAD)`; body — XChaCha20-Poly1305.
- AAD: `flora.messaging.device-to-device-recovery.v2 | recoveryRequestId | userUuid | sourceDeviceUuid | targetDeviceUuid | targetDeviceKeyId | transferredKeyEpochIds | subsetKeyEpochIds | subsetIndex | subsetCount`; `transferredKeyEpochIds`/`subsetKeyEpochIds` в AAD — lowercase UUID, отсортированы, без дублей, разделитель `,` без пробелов; пустые списки запрещены.
- Plaintext: `{ "keyEpochs": [{ keyEpochId, rootKeyBase64Url, accountIdentityEd25519PrivateKeyBase64Url, accountIdentityMlDsa65PrivateKeyBase64Url, accountIdentityEd25519PublicKeyBase64Url, accountIdentityMlDsa65PublicKeyBase64Url, conversationSessions }] }` — тот же per-epoch материал и scoping §10.1. Target обязан проверить, что `keyEpochs[].keyEpochId` (lowercase, sorted, без дублей) **точно равен** `subsetKeyEpochIds`; неполный/лишний subset — `envelope_rejected`, material не применяется.
- Подпись: `canonicalJson(envelope без sourceDeviceSignature)` по preimage §8, домен `flora.messaging.device-to-device-recovery-signature.v2`; обе подписи обязательны; сервер проверяет против сохранённого hybrid signing key source-устройства, не из конверта.
- **Target verification:** target обязан проверить обе `sourceDeviceSignature` по account-bound source bundle/registry (не по `sourceSigningPublicKey` из конверта), `userUuid`, `targetDeviceUuid`, `targetDeviceKeyId`, `transferredKeyEpochIds`, `subsetKeyEpochIds`/`subsetIndex`/`subsetCount` и exact subset §10.4; material не применяется до завершения всех subsets; ошибка — `envelope_rejected`, ключи/сессии не перезаписываются. Server-side проверка не заменяет target-проверку.
- Source-устройство обязано показать target fingerprint (`deviceUuid`/`deviceKeyId` + signing-key fingerprint) и запросить явное подтверждение пользователя для любого pending-target; автоматического approve/consent нет (D74, §3.4). `sourceDeviceSignature` создаётся только после пользовательского подтверждения; без UX confirmation `trustedDeviceApprovalToken` не выдаётся (D30).
- Для target `pending` source до wrap получает pending bundle + approve record от сервера и проверяет `deviceKeyId`, approve-подпись active-устройства той же epoch над target signing keys (§3.4) и `deviceSignature` pending bundle; несовпадение/отсутствие approve — abort; если source не active в target epoch и approve нет — fallback на recovery phrase. Это закрывает подмену pending bundle сервером; `deviceUuid`/`deviceKeyId` без проверки ключей недостаточны.
- Серверный транспорт `POST`/`GET .../recover-key` не меняется: FSM, source active во всех `transferredKeyEpochIds`, target `Pending|Active`, ≤ 64 epochs, TTL ≤ 15 мин, replay по `(recoveryRequestId, subsetIndex)` (точный повтор subset — идемпотентный; другой body с тем же индексом — `409 messaging.e2e.devices.recover_key_subset_conflict`; несогласованные `transferredKeyEpochIds`/`subsetCount`/пересекающиеся subsets — `400 messaging.e2e.devices.recover_key_envelope_invalid`). `version: 1` и невалидная подпись → `400` `messaging.e2e.devices.recover_key_envelope_invalid`.
- **Envelope cap (D61/D64/D65).** `DeviceToDeviceRecoveryEnvelopeV2` ≤ `FSCP_V2_MAX_D2D_ENVELOPE_BYTES = 4194304` canonical JSON UTF-8 bytes (outer object, включая `ciphertextBase64Url`); plaintext одного epoch ≤ `FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES = 2097152` (2 MiB, D2D-specific; §10.1 basis; 2 MiB + 16 B tag → base64url 2 796 224 B ≈ 2.67 MiB; + ML-KEM-768 ciphertext 1 088 B + Ed25519 64 B + ML-DSA-65 3 309 B + metadata < 4 MiB outer); `transferredKeyEpochIds` ≤ 64. Cap binds: **single epoch plaintext > 2 MiB — epoch indivisible, subsets (D64) не дробят epoch, поэтому D2D не применяется: только recovery phrase.** Если каждый epoch ≤ 2 MiB, но full set не помещается в один envelope — в G1/G2 только recovery phrase (D67); subsets (D64; каждый subset ≤ 2 MiB plaintext и ≤ 4 MiB outer; `subsetKeyEpochIds` — целые epochs) отложены post-G2; суммарный plaintext всех subsets ≤ `FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES = 8 MiB` (post-G2); total staged plaintext > 8 MiB — только recovery phrase, D2D не применяется. Oversize — `413 messaging.e2e.devices.recover_key_envelope_too_large`; material не применяется.
- **Single-envelope rule (D67, revision 19).** G1/G2 принимают только `subsetCount = 1`, `subsetIndex = 0`, `subsetKeyEpochIds == transferredKeyEpochIds`; любое значение `subsetCount > 1` → `400 messaging.e2e.devices.recover_key_envelope_invalid`; если full set не помещается в один envelope, применяется только recovery phrase; D64 subset transfer отложен post-G2, staged state в G1/G2 отсутствует.
- **Subset completion (D64; deferred post-G2 by D67).** Target хранит per `(userUuid, recoveryRequestId)` staged state: `transferredKeyEpochIds`, `subsetCount`, received `subsetIndex → { subsetKeyEpochIds, digest }`; material держится в памяти/secure temp и **не применяется** до завершения. Recovery применяется **атомарно** только когда получены все `subsetIndex 0…subsetCount-1`, union `subsetKeyEpochIds` точно равен `transferredKeyEpochIds`, нет пересечений, и каждая подпись/AAD проверены. Partial failure или пропуск subset — no apply; resume/retry недостающих subsets в пределах TTL ≤ 15 мин от первого subset; exact replay того же subset идемпотентен; другой digest при том же индексе — `409 messaging.e2e.devices.recover_key_subset_conflict` (серверный код; `envelope_rejected` — только для локальных проверок target: подпись/AAD/keyEpochId set). После TTL staged state и ключи удаляются, нужен новый `recoveryRequestId`. Vector — `fscp_v2_d2d_subset_transfer`.
- Group sender keys и organizer state в конверт не входят: organizer приходит от другого active device пере-обёрткой §13; групповая история не восстанавливается (D11/U1).

### 10.5. Encrypted history backup v2 (D73)

Key backup восстанавливает root keys и ratchet-сессии, но не `bodyKey` собственных отправок (§6.3) и не device-bound pre-key material потерянных устройств (D58). Формат `HistoryBackupRecordV2` хранит **нормализованные plaintext уже расшифрованных клиентом сообщений**, зашифрованные ключом, производным от пароля аккаунта; сервер хранит только opaque outer record и никогда не получает plaintext, ключ или пароль.

- **Outer record (`HistoryBackupRecordV2Dto`, strict `deny_unknown_fields`):** `{ version: 2, historyFormatVersion: 2, historyRevision, historyBackupKeyId, userUuid, primaryKeyEpochId, kdf, aead, ciphertextBase64Url, createdAt, updatedAt }`; canonical JSON ≤ `FSCP_V2_MAX_HISTORY_BACKUP_BYTES = 8 MiB`. `kdf = { name: "argon2id", memoryKiB, iterations, parallelism, saltBase64Url }`, `aead = { name: "xchacha20-poly1305", nonceBase64Url }`; salt 16 B, nonce 24 B; сервер проверяет версию/identity/owner/KDF-границы/size и CAS `historyRevision == stored + 1` (одна current-запись на аккаунт, как §10.3); конфликт ревизии → `409`. `userUuid`/`primaryKeyEpochId` обязаны совпадать с аутентифицированным пользователем и текущей primary epoch.
- **Plaintext:** `{ version: 2, userUuid, primaryKeyEpochId, entries[] }` ≤ `FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES = 4 MiB` canonical JSON; `entries ≤ 4096`, каждый entry `{ wireHashBase64Url: b64u(SHA-256(UTF8(exact fscp2 wire))), createdAt, plaintext }` (`FscpMessagePlaintext`); ordered/pruned by `createdAt`; dedup по `wireHashBase64Url`. `historyKey = Argon2id(UTF8(account password), kdf.salt, memoryKiB, iterations, parallelism, output 32 B)`, exact UTF-8 без нормализации; `historyKey` открывает outer ciphertext с AAD `flora.messaging.history-backup.v2 | userUuid | historyRevision | historyBackupKeyId | primaryKeyEpochId | kdf.name | kdf.memoryKiB | kdf.iterations | kdf.parallelism | kdf.saltBase64Url | aead.name`; client отклоняет неизвестные поля, KDF вне `[65 536 KiB, 262 144 KiB]` / `[3, 16]` iterations, `parallelism != 1`, oversize, malformed ids и любую ошибку AEAD до использования данных.
- **Endpoints и защита:** `GET/PUT/POST /api/messaging/e2e/history-backup?deviceUuid=...` (GET → `{ historyBackup }`, PUT/POST → `204`; запись идёт с retry на `409` с перечитыванием/merge; данные не перезаписываются при невозможности открыть текущую запись). При включённой защите истории (или защите чатов) запрос требует валидного `X-Flora-Device-Proof` и доверенного устройства (§3.4); недоверенное устройство получает `403` и не получает историю до подтверждения. Ротация пароля перешифровывает запись (`mergeHistoryBackupEntries`/`rotateHistoryBackupPassword`). v1 history backup не читается (ADR-26).
- **Клиентский кэш (необязательно).** Клиент может кэшировать производный материал `historyKey` + `kdf` (никогда не пароль) в device-sealed хранилище с привязкой к owner; кэш очищается при logout/смене аккаунта. Серверные проверки защиты истории применяются к каждому запросу независимо от наличия кэша.
- **Default KDF новой записи.** Пока записи нет, клиент выбирает `kdf` детерминированно от owner: `saltBase64Url = b64u(SHA-256(UTF8("flora.fscp.v2.history-backup.default-kdf.v1 | " + userUuid))[0..16])`, остальные параметры — минимумы §10.5 (`argon2id`, 65 536 KiB, 3 итерации, `parallelism = 1`). Так все устройства одного аккаунта независимо выводят один и тот же `historyKey` до первой загрузки и открывают запись, созданную другим устройством; при существующей записи ключ всегда выводится из `record.kdf`. Ротация пароля выбирает свежую случайную соль.

---

## 11. Media v2

Media block в plaintext:

```json
{
  "kind": "image",
  "assetUuid": "uuid",
  "encryption": {
    "version": 2,
    "algorithm": "xchacha20-poly1305-stream",
    "keyBase64Url": "...",
    "headerBase64Url": "...",
    "chunkSize": 65536,
    "size": 123456
  }
}
```

- Файл шифруется libsodium `crypto_secretstream_xchacha20poly1305` с per-file 32-byte key и 24-byte header.
- `chunkSize` MUST equal `65536`; любое другое значение — `malformed_plaintext`; каждая chunk аутентифицируется; final tag обязателен.
- Wire-формат потока: `header(24) || chunk_ciphertext_1 || … || chunk_ciphertext_k`; каждая chunk ciphertext = plaintext chunk + 17 B (Poly1305 tag + secretstream-служебный байт); длина потока = `24 + size + 17 × max(1, ceil(size / 65536))`; `size` — длина plaintext в байтах.
- Per-kind caps (revision 20): the cap applies to the **encrypted stream length**, matching `MAX_*` upload checks: image ≤ 5 MiB (`MAX_MESSAGE_IMAGE_BYTES`), voice ≤ 14 MiB (`MAX_VOICE_ASSET_BYTES`), video ≤ 36 MiB (`MAX_MESSAGE_VIDEO_BYTES`); `size` MUST equal the decrypted plaintext length; encrypted stream length MUST equal `24 + size + 17 × max(1, ceil(size / 65536))` and MUST be ≤ the kind cap; the maximum accepted `size` is the largest plaintext length whose stream length fits the cap; over-cap or mismatch → `malformed_plaintext` на клиенте и существующая asset-limit ошибка сервера; v2-клиент не загружает выше cap.
- `messageKey`/`bodyKey` не переиспользуются как file key.
- v1 `AES-GCM` descriptor **не читается**; v1 media retired.
- Сервер хранит encrypted object; plaintext media байты не видит.

---

## 12. Groups v2 — sender keys

`fscpg2:` + base64url(JSON). Максимум 128 участников; MLS для больших групп — v2.1, не FCS-2.

### 12.1. Sender key

Каждый sender device имеет `senderKeyId = UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, "flora.fscp.v2.sender-key|" + groupUuid + "|" + senderUserUuid + "|" + senderDeviceUuid + "|" + keyEpochId + "|" + generation)`, 32-byte `chainKey`, `iteration` (u32) и `generation` (u32). Sender key распределяется участникам через 1:1 FCS-2 сообщение с plaintext:

```json
{
  "type": "group-sender-key",
  "version": 2,
  "groupUuid": "uuid",
  "keyEpochId": "uuid",
  "senderUserUuid": "uuid",
  "senderDeviceUuid": "uuid",
  "senderKeyId": "uuid",
  "senderKeyGeneration": 0,
  "chainKeyBase64Url": "...",
  "iteration": 0
}
```

Новый участник получает **собственный** sender key каждого участника от самого участника: 1:1 distribution message обязан иметь `senderUserUuid`/`senderDeviceUuid`, равные отправителю 1:1 envelope; получатель отклоняет несовпадение; `senderSigningPublicKey` должен совпадать с registry. Distribution идёт отдельным plaintext `type: "group-sender-key"`; §6.2 `blocks` применяется только к user content. Член группы не может распространять чужой sender key. Восстановление group sender keys не предусмотрено (backup §10.1 и D2D §10.4 их не содержат; групп в production нет — D11/U1); recovered device групповую историю не читает, автоматической пере-выдачи нет. При удалении участника/устройства — ротация sender keys; старые ключи не переиспользуются.

### 12.2. Group envelope

```json
{
  "version": 2,
  "cryptoSuite": "FCS-2",
  "groupUuid": "uuid",
  "keyEpochId": "uuid",
  "messageUuid": "uuid",
  "messageKeyId": "uuid",
  "senderUserUuid": "uuid",
  "senderDeviceUuid": "uuid",
  "createdAt": "utc",
  "senderKeyId": "uuid",
  "senderKeyGeneration": 0,
  "iteration": 0,
  "ciphertextBase64Url": "...",
  "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
  "senderSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
  "senderSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
}
```

```text
MK = HMAC-SHA-256(chainKey, 0x01)
nextChainKey = HMAC-SHA-256(chainKey, 0x02)
bodyAad = "flora.messaging.group-message.v2 | groupUuid | keyEpochId | messageUuid |
          messageKeyId | senderUserUuid | senderDeviceUuid | senderKeyId | senderKeyGeneration | iteration | createdAt"
```

Signature domain: `flora.messaging.group-envelope-signature.v2`. Обе подписи обязательны.

Получатель хранит `senderKeyId → { senderKeyGeneration, chainKey, nextIteration }`:

- принимается `iteration == nextIteration` или `iteration > nextIteration` в пределах `FSCP_V2_MAX_GROUP_SKIP = 1000` (пропущенные ключи хранятся ≤ 1000, затем цепочка продвигается);
- `iteration < nextIteration` или `senderKeyGeneration < stored` → `envelope_rejected` (`group_replay_or_rollback`), состояние не меняется;
- `senderKeyGeneration > stored` заменяет состояние (новая цепочка); разрыв generation > 1 допускается только вместе с новым distribution message;
- distribution message с `senderKeyId` не из UUIDv5-деривации или `generation` ниже сохранённого отклоняется.

### 12.3. Server

Сервер проверяет: `fscpg2:`/форма/лимиты; `senderUserUuid` — активный участник; `senderDeviceUuid` — активное устройство; `senderKeyId` == UUIDv5("flora.fscp.v2.sender-key|" + groupUuid + "|" + senderUserUuid + "|" + senderDeviceUuid + "|" + keyEpochId + "|" + senderKeyGeneration); `iteration` уникален для `(senderKeyId, iteration)`; подпись; `senderSigningPublicKey` совпадает с registry устройства; лимит 128. Payload не расшифровывается. Per-recipient ML-KEM в группе запрещён.

---

## 13. Organizer v2

`fscporg2:` + base64url(JSON).

```json
{
  "version": 2,
  "cryptoSuite": "FCS-2",
  "ownerUserUuid": "uuid",
  "keyEpochId": "uuid",
  "revision": 1,
  "updatedAt": "utc",
  "recipients": [
    {
      "deviceUuid": "uuid",
      "recipientDeviceKeyId": "uuid",
      "ephemeralPublicKeyBase64Url": "...",
      "kemCiphertextBase64Url": "...",
      "saltBase64Url": "...",
      "keyAead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
      "wrappedStateKeyBase64Url": "..."
    }
  ],
  "ciphertextBase64Url": "...",
  "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
  "senderSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
  "senderSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
}
```

- `stateKey = random(32)`; body XChaCha20-Poly1305; `stateKey` заворачивается на **каждое** активное устройство владельца: `ss = X25519(ephemeral, device.signedPreKeyDh)`, `(ss_kem, ct) = ML-KEM-768.Encaps(device.signedPreKeyMlKem)`, `wrapKey = HKDF-SHA-256(salt 32 B, ss || ss_kem, info=AAD)`.
- AAD body: `flora.messaging.chat-organizer.v2 | ownerUserUuid | keyEpochId | revision | updatedAt`.
- AAD key: `flora.messaging.chat-organizer-key-envelope.v2 | ownerUserUuid | keyEpochId | revision | recipientDeviceUuid | recipientDeviceKeyId`.
- `revision` монотонный; сервер принимает только `stored + 1` (409 при гонке). `recipients[]` сортируется по `(deviceUuid, recipientDeviceKeyId)` lowercase до подписи; несортированный массив отклоняется.
- При revoke/удалении устройства владелец создаёт новый `stateKey` и новый organizer envelope с `revision + 1`, заворачивая его только в оставшиеся active-устройства; старый `stateKey` для новых envelope не используется. При approve/enroll нового active-устройства владелец пере-оборачивает текущий `stateKey` на новое устройство с `revision + 1`.
- Подпись гибридная, домен `flora.messaging.chat-organizer-signature.v2`. Сервер payload не читает.
- **Клиент-получатель** обязан проверить обе половины `senderSignature` по account-bound bundle владельца, AAD body/key, `recipientDeviceKeyId`, `revision` и `recipients[]` до применения state; ошибка — state не применяется, UI показывает generic error. Server-side проверка не заменяет client-side.
- AEAD plaintext — organizer state v2: exact v1 `FscpOrganizerStatePlaintext` schema ([`groups_and_organizer.md`](groups_and_organizer.md) §2.1) with `type: "chat-organizer"`, `version: 2`, `entities[]` (`id/kind/label/icon/avatarUri/memberPeerUuids/memberConversationUuids/createdAtMs`), `archivedByPeer`, `mutedByPeer`, `archivedByConversation`, `mutedByConversation`, `clientUpdatedAt`; поля `folders` не существует; неизвестные поля/kind игнорируются (forward-compat); padding — §6.2 `padPlaintextJsonV2`; v1 wire не читается.
- **Сервер:** проверяет `fscporg2:`/base64url/JSON; `version == 2`; `cryptoSuite == "FCS-2"`; `ownerUserUuid` == аутентифицированный пользователь; `keyEpochId` == текущая primary epoch; `revision == stored + 1` (409 при гонке); `recipients[]` — ровно активные устройства владельца в canonical order `(deviceUuid, recipientDeviceKeyId)` lowercase, уникальные `deviceUuid`/`recipientDeviceKeyId`, `recipientDeviceKeyId` соответствует device/epoch; `ephemeralPublicKey` 32 B, `kemCiphertext` 1088 B, `salt` 32 B, nonce 24 B, `wrappedStateKey` 48 B; `senderSigningPublicKey` == registry; гибридная подпись по §8; wire/inner/recipients limits (≤ 16). Payload не расшифровывается.

---

## 14. Notification preview v2

`fscpnp2:` — отдельный компактный wire; не MessageEnvelope.

```json
{
  "version": 2,
  "cryptoSuite": "FCS-2",
  "previewId": "uuid",
  "wireMessageUuid": "uuid",
  "wireSha256Base64Url": "...",
  "conversationUuid": "uuid",
  "senderUserUuid": "uuid",
  "recipientUserUuid": "uuid",
  "recipientInstallationUuid": "uuid",
  "recipientPreviewKeyId": "uuid",
  "issuedAt": "utc",
  "expiresAt": "utc",
  "ephemeralPublicKeyBase64Url": "...",
  "kemCiphertextBase64Url": "...",
  "saltBase64Url": "...",
  "ciphertextBase64Url": "...",
  "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
  "senderSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
  "senderSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
}
```

- Installation key — гибрид `X25519 + ML-KEM-768`; public halves — `UserDeviceKey` v2 `previewKey`; `previewKey` может быть `null` (web, D28), тогда устройство не получает preview; `recipientPreviewKeyId` совпадает с `previewKey.keyId` active bundle; сервер проверяет bundle; rotation — новый `keyId`; старые preview истекают ≤ 24 ч; private halves only in native secure storage; web-клиент preview v2 не реализует, web-preview требует отдельного записанного решения и sealed-vault.
- Web preview v2 **не реализуется** (D28): private preview keys — native secure storage; web-клиенты публикуют `previewKey: null` и получают generic push без preview; любая web-preview — new ADR + sealed-vault design post-G2, вне `P-FCS2`.
- `ss_x25519 = X25519(ephemeralPrivate, previewKey.dhPublicKey)`, `(ss_mlkem, kemCiphertext) = ML-KEM-768.Encaps(previewKey.mlKemPublicKey)`, `wrapKey = HKDF-SHA-256(salt 32 B, ss_x25519 || ss_mlkem, info=AAD)`, body XChaCha20-Poly1305; порядок IKM — классика первая, PQ вторая.
- Plaintext: `{ "preview": string, "kind": "text|image|voice|video|mixed", "pad": string }`; ≤120 Unicode code points; `pad` — `"0"`-строка до наименьшего бакета `{128,256,512,768} B`, который ≥ `withOverhead`; `utf8Length` измеряется по compact JSON **без** поля `pad`; `withOverhead = utf8Length + 9` учитывает `,"pad":""` ровно один раз; `padLen = bucket - withOverhead`; итоговая длина JSON = `bucket`; если `withOverhead > 768` — ошибка; итоговый JSON — compact и оканчивается `}` (D46). `recipientInstallationUuid` — installation id устройства; если отдельных installations нет — равен `deviceUuid`.
- AAD: `flora.notifications.message-preview.v2 | previewId | wireMessageUuid | wireSha256Base64Url | conversationUuid | senderUserUuid | recipientUserUuid | recipientInstallationUuid | recipientPreviewKeyId | issuedAt | expiresAt`.
- `wireSha256Base64Url = b64u(SHA-256(exact UTF-8 fscp2 wire))`; сервер сверяет digest, `wireMessageUuid`, участников и sender signing key.
- Подпись гибридная, домен `flora.notifications.message-preview-signature.v2`; preimage — §8; TTL ≤ 24 ч; decoded canonical JSON ≤ 12 KiB, wire-контейнер (prefix + base64url) ≤ 16 392 символа (errata D69, 2026-11-28; independent review pending). Ошибка/stale/oversized — generic push, сообщение не блокируется.
- **Клиент-получатель** обязан проверить обе половины `senderSignature`, AAD §14, `wireSha256Base64Url` по exact referenced `fscp2:` wire и `recipientPreviewKeyId` до показа preview; иначе preview не показывается, используется generic push. Server-side проверка не заменяет client-side.

### 14.1. Сервер

Сервер не расшифровывает preview. Проверяет:

1. `fscpnp2:`/base64url/JSON; `version == 2`; `cryptoSuite == "FCS-2"`;
2. UUID-поля lowercase; `issuedAt`/`expiresAt` — §8; `issuedAt < expiresAt`; TTL ≤ 24 ч; `wireSha256Base64Url` 32 B; `ephemeralPublicKey` 32 B; `kemCiphertext` 1088 B; `salt` 32 B; nonce 24 B; decoded canonical JSON ≤ 12 KiB, wire-контейнер ≤ 16 392 символа (D69);
3. referenced `wireMessageUuid` существует, его участники совпадают с `senderUserUuid`/`recipientUserUuid`/`conversationUuid`; `SHA-256(exact fscp2 wire)` == `wireSha256Base64Url`; `recipientPreviewKeyId` — active `previewKey.keyId` устройства получателя; устройство с `previewKey: null` не получает preview (generic push); `senderSigningPublicKey` — active registry key `senderDeviceUuid` referenced wire;
4. обе половины `senderSignature` валидны по §8;
5. ошибка/stale/oversized — generic push, preview не доставляется, сообщение не блокируется; preview не логируется открытым текстом.

---

## 15. Franking v2

- `frankingKey = random(32)` per message; передаётся получателю **внутри** body (`frankingKeyBase64Url`).
- `commitInput`:
  ```text
  flora.fscp.franking.v2 | conversationUuid | messageUuid | senderUserUuid |
  senderDeviceUuid | receiverUserUuid | createdAt | base64url(SHA-256(UTF8(paddedPlaintextJsonV2)))
  ```
  Хешируется ровно тот padded plaintext, который зашифрован в body (включая `pad`).
- `frankTag = HMAC-SHA-256(frankingKey, commitInput)`; `frankTagBase64Url` — top-level поле конверта, входит в canonical JSON и AAD тела.
- Квитанция подтверждает получение `frankTag` и `serverReceivedAt`; сервер не хранит `frankingKey` и не может проверить HMAC. Корректность тега/контента доказывается только при disclosure, когда получатель раскрывает `frankingKey` и padded plaintext.
- Серверная квитанция v2:
  ```json
  {
    "version": 2,
    "cryptoSuite": "FCS-2",
    "receiptId": "uuid",
    "serverKeyId": "uuid",
    "receiptPayloadBase64Url": "...",
    "serverSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
    "serverSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
  }
  ```
  `receiptPayload = "flora.fscp.franking-receipt.v2 | receiptId | serverKeyId | frankTagBase64Url | messageUuid | conversationUuid | senderUserUuid | senderDeviceUuid | receiverUserUuid | serverReceivedAt"`; `serverReceivedAt` — §8 exact date format; `receiptPayloadBase64Url = base64url(UTF-8(receiptPayload))`; подпись — над UTF-8 байтами `receiptPayload`, не над base64url-строкой; верификатор декодирует поле, сверяет `receiptId`/`serverKeyId` из payload с outer-полями (несовпадение — отказ) и проверяет подпись по декодированным байтам. Подпись — обе половины, домен `flora.fscp.franking-receipt.v2`.
- Серверный franking-ключ — гибридная пара Ed25519 + ML-DSA-65 с `serverKeyId`, публикуется в franking key registry/transparency log; rotation — overlap ≥ 2 активных `serverKeyId`; `serverSigningPublicKey` в receipt обязан побайтово совпадать с registry-ключом для `serverKeyId`; неизвестный `serverKeyId`, отсутствие записи или несовпадение любой половины — `unverifiable`; проверка подписи только по встроенному ключу без registry-anchor запрещена.
- Franking v2 — только 1:1; group envelope тега не несёт.
- Жалоба/disclosure (D57). Получатель раскрывает жюри независимые кортежи `FscpFrankingTupleV2`:

```json
{
  "version": 2,
  "plaintextBase64Url": "...",
  "frankingKeyBase64Url": "...",
  "frankTagBase64Url": "...",
  "receipt": {
    "version": 2,
    "cryptoSuite": "FCS-2",
    "receiptId": "uuid",
    "serverKeyId": "uuid",
    "receiptPayloadBase64Url": "...",
    "serverSigningPublicKey": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." },
    "serverSignature": { "ed25519Base64Url": "...", "mlDsa65Base64Url": "..." }
  },
  "messageUuid": "uuid",
  "conversationUuid": "uuid",
  "senderUserUuid": "uuid",
  "senderDeviceUuid": "uuid",
  "receiverUserUuid": "uuid",
  "createdAt": "utc"
}
```

`plaintextBase64Url = b64u(exact paddedPlaintextJsonV2 bytes)` — ровно тот padded plaintext, что зашифрован в body (включая `pad`); `frankingKeyBase64Url`/`frankTagBase64Url` — 32 B; `receipt` — v2 receipt объект выше. Верификация: (1) decode `plaintextBase64Url` → пересобрать `commitInput` (§15) → `HMAC-SHA-256(frankingKey, commitInput) == frankTag`; (2) проверить обе половины `receipt.serverSignature` по registry-ключу `serverKeyId` и byte-equality `receipt.serverSigningPublicKey`; (3) сверить `receipt` payload metadata (`frankTagBase64Url`/`messageUuid`/`conversationUuid`/участники/`serverReceivedAt`) с outer tuple; `createdAt` не входит в `receiptPayload` — он связан через HMAC `commitInput` (tuple `createdAt` — вход HMAC), поэтому проверяется пересчётом HMAC, а не сравнением с receipt; любое расхождение — `unverifiable`. Bundle — `{ "version": 2, "cryptoSuite": "FCS-2", "bundleUuid": "uuid", "tuples": [ ... ] }`, 1…20 кортежей, каждый проверяется отдельно, порядок не влияет на результат. AAD-контекст wrap — `flora.fscp.franking-wrap.v2 | bundleUuid`; sealed transport и recipient keys жюри — FGP (вне FCS-2 wire). Vector — `fscp_v2_franking_disclosure`.
- **G1/G2 scope (D68, revision 19):** franking v2 wire/receipt/server keys отложены post-G2; на G2 `emitFrankTag` остаётся off, untagged send принимается; §15 остаётся нормативным для post-G2; franking receipt/server-key векторы в G1/G2 не входят.
- Franking optional в v2; при включённой политике (`emitFrankTag`) сервер отклоняет untagged send. v1.1 wire retired.

---

## 16. Ошибки

- Пользовательский текст: `Не удалось расшифровать` (exact).
- v1-wire, неизвестный suite, missing key, несовпадение подписи, ratchet failure → этот текст.
- Серверный send v1/unknown suite → HTTP `400`, `code = "messaging.e2e.wire.unsupported_suite"`; запись не создаётся.
- Серверный send v2: `messaging.e2e.wire.recipients_limit_exceeded`, `messaging.e2e.wire.envelope_too_large`, `messaging.e2e.wire.malformed_envelope`, `messaging.e2e.wire.message_uuid_conflict`, `messaging.e2e.wire.recipients_incomplete` (409; stale/incomplete recipient set, клиент пересобирает с новым `messageUuid`) → HTTP `400`/`409`; запись не создаётся.
- v2 lifecycle/security codes: `messaging.e2e.epochs.step_up_required` (403), `messaging.e2e.epochs.not_allowed_in_current_account_state` (409), `messaging.e2e.key_backup.revision_below_watermark` (409), `messaging.e2e.recovery_backup.revision_below_watermark` (409), `messaging.e2e.key_backup.revision_conflict` (409), `messaging.e2e.recovery_backup.revision_conflict` (409), `messaging.e2e.recovery_backup.epoch_mismatch` (409), `messaging.e2e.recovery_backup.not_found` (404), `messaging.e2e.key_backup.unsupported_version` (400), `messaging.e2e.recovery_backup.unsupported_version` (400), `messaging.e2e.key_backup.kdf_not_allowed` (400), `messaging.e2e.recovery_backup.kdf_not_allowed` (400), `messaging.e2e.devices.recover_key_envelope_invalid` (400), `messaging.e2e.devices.recover_key_envelope_too_large` (413), `messaging.e2e.devices.recover_key_subset_conflict` (409; G1/G2 single-envelope replay conflict; multi-subset conflict post-G2, D67), `messaging.e2e.devices.approval_not_found` (404; owner-scoped `GET .../devices/{deviceId}/approve`: no approve record or a foreign account — the existence of another account's record is not disclosed), `messaging.e2e.devices.prekey_lease_request_invalid` (400; D63), `messaging.e2e.devices.pending_limit_exceeded` (409); backup/epoch/devices не создаются.
- Revision 10/11 codes: `messaging.e2e.wire.prekey_lease_expired` (400), `messaging.e2e.devices.bundle_revision_conflict` (409), `messaging.e2e.key_backup.epoch_mismatch` (409), `messaging.e2e.key_backup.identity_conflict` (409), `messaging.e2e.key_backup.merge_conflict` (409), `messaging.e2e.key_backup.manifest_mismatch` (409), `messaging.e2e.key_backup.too_large` (413; only after D62/D66 boundary policy, no write); запись/epoch/device не создаются.
- Серверный read возвращает opaque wire; клиент не различает v1/v2.
- Raw libsodium/English errors не выводятся.

Клиентские категории:

- `envelope_rejected`: `not_fscp_wire`, `malformed_envelope`, `signature_missing`, `signature_invalid`, `no_recipient_entry`, `malformed_plaintext` — сессию не трогает;
- `key_mismatch_suspect`: `key_unwrap_failed`, `body_decrypt_failed` — накапливается; 3 подряд → `compromised_local` только для этой сессии; успешный decrypt сбрасывает.

---

## 17. Vectors и гейты

Обязательные векторы:

- FIPS 203/204 KAT: ML-KEM-768 encaps/decaps, ML-DSA-65 sign/verify;
- `fscp_v2_wire_validator_v1`: позитив + негативы серверной последовательности §7 (порядок проверок, replay-before-registry-active/epoch/freshness, точные строки ошибок; `recipients_incomplete` для неполного/устаревшего набора, включая inactive/revoked recipient device, и `malformed_envelope` для structural malformed; отсутствие/`pending`/`revoked` registry-записи отправителя → `malformed_envelope`, server-side TOFU отсутствует);
- `fscp_v2_pqxdh_transcript`: полный handshake A→B с промежуточными значениями; OPK и no-OPK (`oneTimePreKeyId = null`) варианты; `sessionId` derivation;
- `fscp_v2_message_transcript`: body, recipient wraps с `sessionId`, canonical, hybrid signature, `fscp2:` wire; sender/receiver epochs различаются и каждая сторона проверяет свою epoch через `recipientDeviceKeyId`/bundle;
- `fscp_v2_ratchet`: N шагов, out-of-order, skipped keys, PN/N; `sessionId` в header;
- `fscp_v2_session_establishment`: simultaneous initiation (две направленные сессии), duplicate handshake, lost first message (handshake repeated until ack), out-of-order first/later, preferred min `sessionId`, unknown `sessionId` без handshake, consumed OPK same-session re-reference accepted / different sender-session rejected; same `sessionId` с другим transcript → `envelope_rejected`;
- `fscp_v2_initiator_ready`: initiator отправляет handshake, принимает первый ответ responder без handshake; deadlock отсутствует; неизвестная сессия без state по-прежнему reject;
- `fscp_v2_backup`/`fscp_v2_recovery`: 24 слова, PQ private keys, `initiatorKeyEpochId`/`responderKeyEpochId` для locally/peer-initiated сессий, KDF input/domain, AAD с `kdf.*`/`aead.name`, multi-device merge (два `ownDeviceUuid`, CAS revision); negatives (KDF input mismatch, metadata tamper, aead downgrade, backup revision rollback);
- `fscp_v2_safety_number`: обе `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` identity-пары, сортировка по ключам, одинаковый SHA-512 у обеих сторон при разных epoch; негатив — preimage с одной epoch/перепутанными epoch и ключами;
- `fscp_v2_device_approve`: hybrid approve v2 + негативы (одна подпись, чужое approving-устройство, v1-домен);
- `fscp_v2_device_bundle_signature`, `fscp_v2_media_plaintext`, `fscp_v2_canonical_unicode`, `fscp_v2_self_copy_count`: точный bundle/account preimage (account identity public keys включены, `signature` исключён; `previewKey: null`), media block plaintext/padding, non-BMP canonicalization, 31/32 recipient count; old-epoch self-copy negative — active sender device outside the envelope epoch → `409 messaging.e2e.wire.recipients_incomplete`; негатив — подмена account identity keys без пересчёта `deviceSignature`;
- `fscp_v2_device_enrollment`: pending → active bundle, `bundleRevision`/active `PUT .../bundle`, OPK/preview retention, approve, D2D source fingerprint/explicit confirmation для любого pending target (no automatic approval, D74), pending cap 16/TTL 24 h; негативы (pending bundle принят как active, auto-approve-consent route → `403 auto_approve_disabled`, re-enroll с тем же `deviceUuid`, pending over cap → `pending_limit_exceeded`, lower/equal `bundleRevision` → `bundle_revision_conflict`);
- `fscp_v2_auto_approve_disabled` (D74): `POST .../auto-approve-consent` always returns `403 messaging.e2e.devices.auto_approve_disabled`; `GET .../pending-devices.autoApproveDeviceUuids` is always `[]`; manual approve still verifies approve-signature and target bundle/approve-signature over services (D30);
- `fscp_v2_bootstrap`: existing v1 account `active` step-up / `locked` / `active_new_epoch`; first-device/one-time/409/v1-identity negatives;
- `fscp_v2_new_account_init`: `not_initialized` → active, v2 backup + active bundle + hybrid identity, idempotency/UX, repeat/second init 409, no step-up;
- `fscp_v2_prekey_lease`: single OPK lease, `reserved` TTL/expiry, rate-limit, concurrent/reissue negatives; request `{recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId, idempotencyKey}` and its negatives;
- `fscp_v2_prekey_lease_request`: valid request; missing/mismatched/unknown `recipientDeviceKeyId` → `400 messaging.e2e.devices.prekey_lease_request_invalid`, no OPK reserved; idempotent replay of the same request; `fscp_v2_lease_bundle_identity` covers a valid bundle of another device (D63);
- `fscp_v2_prekey_lease_snapshot`: published active bundle + lease descriptor; negative — empty-pool snapshot signature, OPK absent from signed pool, lease-owner mismatch, expired descriptor;
- `fscp_v2_bundle_revision_inflight`: exact-wire send signed at revision N while registry is N+1; retained previous revision accepted within `FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS = 1800` (first acceptance of a non-stored wire only); `PUT .../bundle` still `stored + 1`; client accepts older revision only with security-field equality; stored exact replay after retained-set eviction returns the stored result; negative — unretained revision (outside 1800 s)/security-field mismatch on a first non-stored acceptance; a new send reusing an evicted wire without a new `messageUuid` is rejected;
- `fscp_v2_backup_manifest`: manifest field names and byte-equality; negative — omitted/extra plaintext epoch, cosmetic `epochSetRevision` bump with unchanged hash;
- `fscp_v2_bundle_identity_rebind`: device-valid signature with different `accountIdentity` public keys for the same `(userUuid, keyEpochId)` → client `envelope_rejected` + key-change warning + verified/safety-number reset; registry/`KeyEpochPublicIdentity` mismatch also rejected (D54);
- `fscp_v2_first_contact_tofu` (ADR-30): first-contact TOFU auto-fixes `(senderUserUuid, keyEpochId)` anchor without UI key-change banner; rebind still yields `envelope_rejected` + key-change warning + verified/safety-number reset (D54); durable anchor across restart is a separate mobile engineering slice (currently process-local);
- `fscp_v2_lease_bundle_identity`: lease returns a valid bundle of device X for requested device Y — `bundle.userUuid`/`deviceUuid`/`deviceKeyId` mismatch → abort before Encaps; no OPK consumed (D55);
- `fscp_v2_recipients_incomplete`: receiver approves a new device or includes an inactive/revoked recipient device → `409 messaging.e2e.wire.recipients_incomplete`; client re-fetches devices, rebuilds envelope+signature with a new `messageUuid`; structural malformed (duplicates/foreign user/unsorted/missing receiver) still `400 malformed_envelope` (D59/M15);
- `fscp_v2_limits_basis`: exact boundaries for outer backup 12 MiB, backup plaintext 8 MiB, one epoch 4 MiB, session `ratchetStateBase64Url` 96 KiB encoded, sessions/epoch 256; base64url overhead is already included where the limit is encoded; body/entry/bundle use the stated basis (D56/D62);
- `fscp_v2_backup_budget_prune`: over-budget state prunes own oldest `skipped` first, then auto-prunes only fully unused own sessions (`sendN == 0`, `recvN == 0`, empty `skipped`, no locally recorded sent messages); negative — a session with `sendN > 0` or `recvN > 0` is not auto-pruned and requires explicit user confirmation; decline → `413 key_backup.too_large`, no write, warning; foreign sessions untouched; no silent eviction (D62/D66);
- `fscp_v2_skipped_cap`: 512 skipped entries accepted, 513 → `ratchet_limit_exceeded`; forward jump 512 accepted, 513 rejected; `ratchetStateBase64Url` ≤ 96 KiB encoded (D60/D62);
- `fscp_v2_d2d_envelope_limit`: 4 MiB envelope boundary accepted, +1 → `413 messaging.e2e.devices.recover_key_envelope_too_large`; D2D per-epoch plaintext 2 MiB accepted; **single epoch +1 byte → recovery phrase only, D2D not applied (subsets do not split an epoch)**; **in G1/G2 a multi-epoch full set where every epoch ≤ 2 MiB but the full set exceeds one envelope → recovery phrase only (D67); subset transfer (D64) is post-G2**; 2 MiB plaintext + tag → base64url 2 796 224 B ≈ 2.67 MiB < 4 MiB outer; total staged plaintext > 8 MiB → recovery phrase only (post-G2); oversize falls back to recovery phrase (D61/D64/D65);
- `fscp_v2_d2d_subset_transfer`: full set split into several subsets; all subsets carry the same `transferredKeyEpochIds`/`subsetCount`; union equals full set; atomic apply only after all indexes; partial failure/resume/TTL; duplicate index with different bytes → `409 messaging.e2e.devices.recover_key_subset_conflict` (D64; D67: post-G2; G1/G2 single-envelope only);
- `fscp_v2_franking_disclosure`: tuple/bundle build+verify; tampered plaintext/tag/receipt/identity metadata → `unverifiable` (D57; D68: post-G2);
- `fscp_v2_unlock_complete_backup_binding`: payload `primaryKeyEpochId`/`epochSetRevision`; outer `keyBackup` equality включает `backupKeyId`/`backupRevision`/`primaryKeyEpochId`/`epochSetRevision`/`epochSetHashBase64Url`; negative — swapped backup/revision/primary/hash;
- `fscp_v2_backup_passphrase`, `fscp_v2_normal_epoch_rotation`, `fscp_v2_bundle_revision`, `fscp_v2_prekey_lease_expiry`, `fscp_v2_backup_merge`, `fscp_v2_backup_limits`, `fscp_v2_put_key_backup_identity`, `fscp_v2_post_epochs_signature`, `fscp_v2_unlock_payload_encoding`, `fscp_v2_optional_field_presence`, `fscp_v2_preview_pad`: backup passphrase (no account password), normal v2 epoch rotation, `bundleRevision`/active bundle update, lease expiry/idempotency, backup merge/limits, PUT key-backup companion/primary + `epochSetManifest` (`status`/`epochSetHash`), POST epochs signature scope, unlock payload separator, optional/null presence, preview pad length;
- `fscp_v2_backup_watermark`: fresh-install revision below watermark, no overwrite;
- `fscp_v2_recovery_watermark`: recovery revision below watermark или `primaryKeyEpochId != current primary epoch`, no apply;
- `fscp_v2_recovery_records`: один current v2 record, rotation с новым `recoveryKeyId` и revision+1, старый id 404, legacy v1 hidden, no multiple v2 records;
- `fscp_v2_epoch_binding`: sender и receiver имеют разные `keyEpochId`; envelope `keyEpochId` — epoch отправителя, `recipientDeviceKeyId` — epoch получателя; session key не содержит один epoch; server caps проверяются по own primary epoch каждого; safety number обеих сторон совпадает;
- `fscp_v2_session_epoch_state`: `initiatorKeyEpochId`/`responderKeyEpochId` в state/backup для locally/peer-initiated сессий; recovered device импортирует обе;
- `fscp_v2_replay_duplicate_no_compromise`: 3 exact replay старого валидного сообщения не переводят сессию в `compromised_local` и не увеличивают `key_mismatch_suspect`;
- `fscp_v2_preview_key_absent`: `previewKey: null` в bundle, сервер не выбирает устройство, generic push, подпись bundle валидна;
- `fscp_v2_first_recovery`: нет строки `KeyEpochPublicIdentity`; обе половины принимаются atomically; повтор — byte-equality, конфликт — 409;
- `fscp_v2_self_dm`: recipients содержит sending device ровно один раз;
- `fscp_v2_message_replay`: exact replay с OPK (`reserved`→`consumed`→replay) возвращает тот же результат без повторного расхода; different-wire conflict; exact replay after epoch rotation возвращает stored result; **exact replay со stale `createdAt` (>5 мин) возвращает stored result, а не `malformed_envelope`**;
- `fscp_v2_message_replay_epoch`: exact replay сохранённого сообщения после смены epoch, перевода sender device в `pending`/`revoked` или eviction retained `bundleRevision` set возвращает stored result (lookup до active-device registry и без retained-set re-check); different wire — 409; новый send — новый `messageUuid`;
- `fscp_v2_unlock_complete`: v2 `epochIdentityPublicKeys`/`epochUnlockSignatures` с обеими половинами, `flora.messaging.unlock-complete.v2` payload, `epochIdentityPublicKeysHashBase64Url`/`newDeviceKeyBundleHashBase64Url`, byte-equality; negatives (одна половина, v1 `signatureBase64Url`, mismatched sets, hash mismatch);
- `fscp_v2_unlock_complete_v2_domain`: v2 domain/payload и hashes; v1 payload для v2 отклоняется;
- `fscp_v2_d2d_recovery`: build/open, wrap к `targetDeviceKeyId`, AAD (full set + subset fields fixed to the full set), target source-signature verify, exact `subsetKeyEpochIds == transferredKeyEpochIds`; негативы (wrong target, `version: 1`, истёкший TTL, чужая/отсутствующая source-подпись, server-only check, `subsetCount > 1` → `400 messaging.e2e.devices.recover_key_envelope_invalid`); subset completion/overlap/union negatives are post-G2 (`fscp_v2_d2d_subset_transfer`);
- `fscp_v2_media`: STREAM header/chunks/final + `chunkSize != 65536` reject; per-kind stream-length caps and `size`/stream-length consistency (image/voice/video; §11);
- `fscp_v2_group` (**v2.1/post-G2, D17; в G1/G2 не входит**): sender key distribution + group message + rotation + receive-негативы (replay `iteration`, generation rollback, skip > `FSCP_V2_MAX_GROUP_SKIP`);
- `fscp_v2_organizer`, `fscp_v2_organizer_server`, `fscp_v2_organizer_client_verify`, `fscp_v2_preview` (+ signature domain), `fscp_v2_preview_server`, `fscp_v2_preview_client_verify`, `fscp_v2_recovery_plaintext`;

- `fscp_v2_receipt_fields` (D68: post-G2): `receiptId`/`serverKeyId` входят в `receiptPayload`; подмена поля — отказ;
- `fscp_v2_receipt_server_key_mismatch` (D68: post-G2): встроенный `serverSigningPublicKey` обязан совпасть с registry-ключом `serverKeyId`; unknown/mismatch → `unverifiable`;
- `fscp_v2_wordlist_aad`: `wordlist.id`/`wordsCount` в AAD recovery-backup; tamper/unknown id — reject;
- `fscp_v2_client_verify_order`: bundle/account/signature verify до unwrap; no registry + no cached bundle → reject;
- `fscp_v2_signed_prekey_lifetime`: SPK retention epoch и D34 accepted residual; rotation только new epoch/bundle;
- `fscp_v2_franking` + `fscp_v2_franking_receipt` (D68: post-G2; server `serverKeyId`, hybrid verify, неизвестный ключ → `unverifiable`);
- негативы: implicit rejection ML-KEM, подмена `ct`/`pk`, downgrade `fscp1:`, одна из подписей неверна, cross-account envelope swap, ratchet jump > limit, replay `(senderKeyId, iteration)`, v1 approve/`migrate-legacy` после cutover, `opk_lease_other_sender`, `d2d_epoch_set_mismatch`, `recovery_epoch_mismatch`, `preview_sender_key_mismatch`, `organizer_client_signature_invalid`, `preview_client_digest_invalid`, unknown `sessionId` без handshake, `wordlist_aad_mismatch`, `unlock_v2_hash_mismatch`, `safety_number_epoch_mismatch`;
- exact-byte негативы: all-zero X25519 shared secret, bundle↔envelope mismatch, invalid signature не расходует OPK, replay OPK idempotency, consumed OPK re-reference same sender/session accepted, another sender/session rejected, backup revision rollback, recipients overflow, incomplete recipients, handshake device-key mismatch, KDF input mismatch, KDF/AEAD metadata tamper, receipt payload encoding, canonical escaping, clock skew, envelope budget, non-canonical date/padding, safety-number user/epoch binding, pending bundle accepted as active, auto-approve request (disabled, D74) or unapproved pending target, swapped pending bundle, OPK reissued, consumed OPK private deleted before decrypt, signed pre-key private deleted before epoch end, D2D target accepts invalid source signature, backup below watermark, self-DM empty recipients, bootstrap without step-up, receipt field swap, account-identity rebind with valid device signature, lease bundle of another device (user/device/deviceKeyId mismatch), incomplete recipient set after device approve, limit measured on base64 instead of canonical JSON, 513th skipped key, D2D envelope above 4 MiB, franking disclosure tuple tamper, lease request without/mismatched `recipientDeviceKeyId`, inactive recipient classified as malformed instead of incomplete, backup budget without prune policy, D2D subset overlap or partial apply. Franking/receipt negatives (receipt field swap, franking disclosure tuple tamper) are post-G2 (D68).

Требования:

- две независимые реализации: production Rust + independent test-only Python harness; differential обязателен; TS implementation не обязательна после `P6-3a`;
- внешний аудит комбинера, ratchet, композиции подписи, backup и recovery;
- canary: decrypt-failure rate, security events; initial cutover has no wire rollback (no v2 predecessor); canary abort = stop rollout, keep v2-only, fix forward; v1 fallback not restored (D12);
- `documents/test-vectors/**` — regenerate-only; v2-векторы не редактируются руками; `fscp-hybrid-kem-v2draft-v1` — retired at `FCS2-2`; до retirement допускается parity dev consumer (`backend/tests/parity`), production consumer отсутствует; в G1/G2 не входит.

---

## 18. Свойства и ограничения

**Даёт:** PQ-гибридный handshake и подписи; HNDL-защита будущих сообщений; FS/PCS через Double Ratchet (классический DH ratchet); направленные сессии с `sessionId`; аутентификация устройства через account identity binding; safety number v2; 24-словная recovery; XChaCha media; sender keys для групп.

**Не даёт:** PQ-ratchet (v2.1); key transparency (v2.1) — активный сервер по-прежнему может подменить bundle, пока safety number OOB/TOFU не сверен; защиту метаданных (кто/когда/размер); защиту скомпрометированного устройства; восстановление v1-истории/backup (retired).

**Signed pre-key lifetime (D34).** SPK публикуется один раз на epoch и хранится весь epoch; time-based rotation в FCS-2 не вводится; rotation — новая epoch/bundle. Компрометация SPK после epoch покрывается accepted residual «no compromised device protection»; начальные сообщения до первого DH ratchet не защищены от компрометации device keys. Residual принят с owner/date в [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) D34.

**Rollback:** server watermark (D26) — defense-in-depth против частичной компрометации/ошибки; полностью malicious server может откатить backup и watermark одновременно; этот residual принят (E2E не гарантирует availability), key transparency — v2.1. Fresh install не перезаписывает backup выше watermark без явного merge.

**Web preview:** не входит в v2 (D28); native-only preview, web-клиенты получают generic push без preview; любая web-preview — new ADR + sealed-vault post-G2.

**Self-copy epoch (§3.3/§7.8, revision 19):** self-copy set — только active-устройства epoch конверта; old-epoch устройства не включаются и revoke-аются при rotation.

**Self-copy:** отправляющее устройство хранит `bodyKey` локально; если self-entry не был включён и локальное состояние потеряно, собственные отправленные сообщения могут быть нечитаемы. Key backup восстанавливает ratchet state, но не per-message `bodyKey` (accepted data-loss, [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3.1).

**Backup coverage (D11/U1/D58):** group sender keys не входят в backup и не восстанавливаются (группы вне production; восстановление не предусмотрено); organizer state не входит и приходит от другого active device пере-обёрткой §13, иначе теряется. Device-bound pre-key material (device signing/SPK/OPK private halves) не входит в backup: входящие сообщения, адресованные потерянному устройству и ещё не связанные с сохранённым session state, не восстанавливаются (accepted data-loss D58). Trusted-device recovery v2 (§10.4) передаёт root keys, account identity и 1:1 sessions, но не group sender keys/organizer/device-bound pre-key material.

**Skipped keys (D60/D62).** Потолок skipped message keys — 512 на сессию; 512 canonical-JSON entries ≤ ~68 KiB decoded, `ratchetStateBase64Url` ≤ 96 KiB encoded (§10.1), поэтому 1000 не помещаются. При приближении к backup budget клиент прунит свои старые `skipped` первыми (best-effort; accepted residual — out-of-order сообщения могут не расшифроваться); превышение локального лимита — `ratchet_limit_exceeded`, состояние не продвигается.

**Backup budget (D62/D66).** Backup ≤ 12 MiB outer / 8 MiB plaintext / 4 MiB на epoch / 96 KiB encoded на session / 256 sessions на epoch. 16 active devices × 96 KiB × 2 epochs = 3 MiB — валидное multi-device/multi-epoch состояние помещается. На границе клиент прунит свои старые `skipped`, затем auto-prune только полностью неиспользованные own sessions (`sendN == 0`, `recvN == 0`, пустой `skipped`, нет локально записанных отправленных сообщений); сессия с `sendN > 0`/`recvN > 0`/непустым `skipped` не удаляется автоматически и требует explicit user confirmation с visible data-loss warning; отказ — `413 key_backup.too_large`, запись не создаётся; чужие sessions не удаляются; silent eviction запрещён. Accepted residual: auto-pruned `skipped`/unused sessions и user-confirmed delete могут сделать часть исходящих/входящих сообщений нерасшифровываемыми.

**D2D single envelope (D67, revision 19):** G1/G2 принимают только `subsetCount = 1`; full set > one envelope → recovery phrase; D64 subsets post-G2. **Franking (D68, revision 19):** v2 implementation deferred post-G2; G2 accepts untagged with `emitFrankTag` off.

**External audit** — обязательный гейт. До аудита FCS-2 не объявляется production-ready.

---

## 19. Ссылки

- [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md) — FCS-2 suite.
- [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) — FCS-2 only cutover, v1 retirement.
- [`ADR-27`](../adr/adr_27_fcs2_mobile_bootstrap_secret_boundary.md) — mobile bootstrap secret boundary (web-only bootstrap part superseded by ADR-30).
- [`ADR-30`](../adr/adr_30_fcs2_automatic_mobile_onboarding.md) — automatic mobile onboarding, silent first-contact TOFU; auto-approve отменён amendment D74 (2026-12-19).
- [`fscp_v1_historical.md`](fscp_v1_historical.md) — v1 archive.
- [`e2e_security.md`](e2e_security.md) — epochs, backup, recovery, devices.
- [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) — `FCS2-0`.
- [`../fscp_v2_review.md`](../fscp_v2_review.md) — ревью и revision status 2026-11-27.
- [`implementation_plan.md`](../plan/implementation_plan.md) §10A — `P-FCS2`.
