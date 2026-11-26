# FSCP v2 — FCS-2 normative specification

**Статус:** normative target; implementation — `P-FCS2` ([`implementation_plan.md`](../plan/implementation_plan.md) §10A). Внешний аудит — гейт `FCS2-G2`, не отменяет нормативность байтов.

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

**Устройство — единица сессии.** Каждая пара `(ownDeviceUuid, peerDeviceUuid)` имеет отдельную ratchet-сессию. Одно сообщение содержит по одной записи `recipients[]` на каждое активное устройство получателя и отправителя (self-copy).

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
| Password/recovery KDF | `Argon2id` | §10 |
| Random | CSPRNG | OS/WebCrypto |
| Media STREAM | `crypto_secretstream_xchacha20poly1305` | header 24 B, chunk 64 KiB |

Чистый PQ без классики и классика без PQ в FCS-2 запрещены. Обе компоненты гибрида проверяются; отказ любой — отказ операции.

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

Приватные половины хранятся только в encrypted key backup; account identity подписывает device keys этой epoch. Account identity **не** выводится из root key.

### 3.2. Device key bundle

Каждое устройство публикует на сервере `UserDeviceKey` v2:

```json
{
  "version": 2,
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

`deviceKeyId = UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, userUuid + "|" + deviceUuid + "|" + keyEpochId)`; UUID в нижнем регистре. `FLORA_NAMESPACE_DNS_SCOPE = 6ba7b810-9dad-11d1-80b4-00c04fd430c8`.

**Подписи:**

- `deviceSignature` — гибридная подпись device signing key над canonical JSON bundle без `deviceSignature` и `accountIdentity`; домен `flora.fscp.v2.device-key-bundle`.
- `accountIdentity.signature` — гибридная подпись account identity над canonical JSON `{deviceKeyId, userUuid, deviceUuid, keyEpochId, identityDhPublicKey, signingEd25519PublicKey, signingMlDsa65PublicKey, signedPreKeyId, signedPreKeyDhPublicKey, signedPreKeyMlKemPublicKey, oneTimePreKeys, previewKey}`; домен `flora.fscp.v2.account-device-binding`.

Обе подписи обязательны. Устройство без валидной account-identity подписи не принимается. Сервер принимает `accountIdentity` только если `ed25519PublicKeyBase64Url`/`mlDsa65PublicKeyBase64Url` совпадают с `KeyEpochPublicIdentity` для `keyEpochId`; иначе bundle отклоняется. Клиент проверяет то же binding через safety number/registry.

### 3.3. Pre-keys

- `signedPreKey` (X25519 + ML-KEM-768) публикуется один раз на epoch и подписан device signing key.
- `oneTimePreKeys` (X25519 + ML-KEM-768) выдаются сервером at-most-once и удаляются после выдачи.
- При исчерпании one-time pre-keys используется signed pre-key; `oneTimePreKeyId = null`.
- Повторное использование one-time pre-key запрещено.
- `previewKey` публикуется вместе с bundle; rotation — новый `keyId`/bundle; private halves — только native secure storage; preview TTL ≤ 24 ч.
- Лимиты bundle: `UserDeviceKey` ≤ 64 KiB; `oneTimePreKeys` ≤ 100; `previewKey` — один на device/epoch.

---

## 4. Handshake — PQXDH

Инициатор A, получатель B, пара устройств.

**Входы B (публичные):** `IK_DH_B`, `IK_SIG_B`, `SPK_DH_B`, `SPK_KEM_B`, `OPK_DH_B`/`OPK_KEM_B` (если выдан).

1. A генерирует ephemeral `EK_A` (X25519).
2. Классические DH:
   ```text
   DH1 = X25519(IK_DH_A, SPK_DH_B)
   DH2 = X25519(EK_A, IK_DH_B)
   DH3 = X25519(EK_A, SPK_DH_B)
   DH4 = X25519(EK_A, OPK_DH_B)      # если OPK выдан
   ss_x25519 = DH1 || DH2 || DH3 || DH4
   ```
3. PQ KEM:
   ```text
   (ss_mlkem, ct_mlkem) = ML-KEM-768.Encaps(OPK_KEM_B)  # если OPK выдан
   (ss_mlkem, ct_mlkem) = ML-KEM-768.Encaps(SPK_KEM_B)  # иначе
   ```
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
5. Root:
   ```text
   SK = HKDF-SHA-256(salt = 0^32, IKM = ss_x25519 || ss_mlkem,
                     info = UTF8("flora.fscp.v2.root") || transcript,
                     L = 32)
   ```
6. A: `DHs = new X25519`; `DHr = SPK_DH_B`; `RK || CKs = KDF_RK(SK, X25519(DHs, DHr))`; `CKr = empty`. Публичный `DHs` — `ratchetHeader.dhPublic` первого сообщения (не `handshake.ephemeralPublicKey`, который относится только к X3DH).
7. B: `DHs = SPK_DH_B` (keypair); `DHr = ratchetHeader.dhPublic` (ratchet public A); `RK || CKr = KDF_RK(SK, X25519(SPK_DH_B, DHr))`; `CKs = empty`. При первом ответе B выполняет DH ratchet, генерирует новый `DHs`, `RK' || CKs = KDF_RK(RK, X25519(DHs, DHr))`.

Порядок IKM фиксирован: классическая компонента первая, PQ вторая. Подмена `ct_mlkem` уводит получателя на другой `SK` (FIPS 203 implicit rejection), AEAD не открывается.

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
  "dhPublicBase64Url": "...",
  "pn": 0,
  "n": 0
}
```

- `dhPublic` — текущий ratchet public отправителя (32 B);
- `pn` — количество сообщений в предыдущей sending chain;
- `n` — номер сообщения в текущей sending chain.

Header входит в AAD тела и recipient wrap.

### 5.3. Пропущенные сообщения

- Получатель хранит skipped message keys в памяти/локальном хранилище.
- Максимум `FSCP_V2_MAX_SKIPPED_KEYS = 1000` на сессию; максимум forward jump `FSCP_V2_MAX_RATCHET_JUMP = 1000`.
- Превышение — ошибка `ratchet_limit_exceeded`; сессия не продвигается.
- Успешный decrypt сбрасывает счётчик key-mismatch; `FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD = 3` подряд `key_mismatch_suspect` → `compromised_local`.

### 5.4. Session state

Для `(conversationUuid, keyEpochId, ownDeviceUuid, peerUserUuid, peerDeviceUuid)`:

| Состояние | Условие | Поведение |
| --- | --- | --- |
| `uninitialized` | нет обработанного handshake | первое сообщение содержит handshake |
| `ready` | handshake/open успешен | обычный обмен |
| `compromised_local` | revoke, смена identity, reset, 3 подряд key-mismatch | исходящие приостановлены до re-handshake |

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
        "dhPublicBase64Url": "...",
        "pn": 0,
        "n": 0
      },
      "handshake": {
        "version": 1,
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

- `handshake` присутствует только в первом сообщении для конкретной пары устройств; иначе `null`.
- `senderDeviceKeyBundle` присутствует (не `null`), если хотя бы один `handshake` не `null`; один bundle на конверт, не копия на каждого получателя.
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

`kind ∈ {text, voice, image, video}`. Медиа-блоки содержат `assetUuid` и `encryption` descriptor §11; байты ассета в plaintext не входят. Паддинг — `padPlaintextJsonV2`: top-level `"pad"` до бакетов 256 B / 1 KiB (тот же принцип, что v1). Legacy text-форма не принимается: v1 retired.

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
               recipientUserUuid | recipientDeviceUuid | recipientDeviceKeyId |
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

Обе подписи обязательны. `senderSigningPublicKey` входит в подписанный объект. Получатель проверяет обе подписи и совпадение ключа с account-identity binding; несовпадение — отклонить.

---

## 7. Серверная валидация

Сервер **не расшифровывает** payload. Нормативная последовательность:

1. dual-wire: `encryptedForReceiver == encryptedForSender` (Ordinal);
2. непусто; ≤ `FSCP_V2_MAX_WIRE_CHARS = 300000`; префикс `fscp2:`;
3. base64url → inner JSON ≤ `FSCP_V2_MAX_INNER_BYTES = 220000`; корень — объект;
4. `version == 2`; `cryptoSuite == "FCS-2"`;
5. `senderUserUuid` == аутентифицированный отправитель; `senderDeviceUuid` — активное устройство отправителя;
6. `conversationUuid` == UUIDv5(sender, receiver) для DM;
7. `keyEpochId` == текущая primary epoch;
8. `recipients`: 1…32; уникальные `(userUuid, deviceUuid)`; множество `userUuid` ⊆ `{sender, receiver}`; receiver присутствует; записи sender user — только для других активных устройств отправителя (self-device может отсутствовать); устройства получателя активны;
9. каждый recipient: `recipientDeviceKeyId` соответствует устройству и epoch; `ratchetHeader.dhPublic` 32 B; `pn`/`n` ≤ `2^31-1`;
10. `handshake` (если есть): `version == 1`; top-level `senderDeviceKeyBundle` валиден по §3.2 (обе подписи), `accountIdentity` совпадает с `KeyEpochPublicIdentity`; `recipientSignedPreKeyId`/`recipientOneTimePreKeyId` принадлежат получателю; `ephemeralPublicKey` 32 B; `kemCiphertext` 1088 B; one-time pre-key не израсходован (at-most-once); если `handshake` нет — `senderDeviceKeyBundle = null`;
11. body ciphertext 16 B…`FSCP_V2_MAX_BODY_CIPHER_BYTES = 65536`; body nonce 24 B; `aead.name == "xchacha20-poly1305"`;
12. каждый recipient: `keyAead.nonce` 24 B; `wrappedBodyKey` ≥ 16 B; `aead.name == "xchacha20-poly1305"`;
13. `senderSigningPublicKey` — Ed25519 32 B + ML-DSA-65 1952 B; совпадает с top-level `senderDeviceKeyBundle`/registry для `senderDeviceUuid`; `senderSignature` — Ed25519 64 B + ML-DSA-65 3309 B;
14. `verify_envelope_signature_v2` — обе подписи; без расшифровки;
15. `frankTagBase64Url` — `null` или 32 B; если franking обязателен, `null` отклоняется.

Порядок и строки ошибок фиксируются golden `fscp_v2_wire_validator_v1`. Сервер не логирует ciphertext целиком.

**Лимиты:**

| Объект | Лимит |
| --- | --- |
| Текст до шифрования | 20 KiB |
| Body ciphertext | 64 KiB |
| Один recipient entry | 24 KiB |
| Recipients | 32 |
| Wire string | 300 000 chars |
| Inner JSON | 220 000 B |
| Backup v2 | 4 MiB |

---

## 8. Canonical encoding и AAD

- canonical JSON: ключи объектов сортируются по UTF-16 code unit; массивы сохраняют порядок;
- UTF-8 без BOM; base64url без padding; даты ISO-8601 UTC; UUID lowercase;
- `recipients` сортируется до подписи;
- неизвестные поля в strict mode — ошибка; дубликаты ключей — ошибка;
- подпись покрывает canonical-форму; новые имплементации не нормализуют числа/строки.

AAD-домены FCS-2:

```text
flora.messaging.message.v2
flora.messaging.recipient-key-envelope.v2
flora.messaging.group-message.v2
flora.messaging.group-recipient-key-envelope.v2
flora.messaging.chat-organizer.v2
flora.messaging.chat-organizer-key-envelope.v2
flora.notifications.message-preview.v2
flora.fscp.v2.safety-number
flora.fscp.v2.pqxdh
flora.fscp.v2.ratchet
flora.fscp.franking.v2
flora.fscp.franking-receipt.v2
flora.fscp.franking-wrap.v2
```

Signature-домены FCS-2 (не AAD):

```text
flora.fscp.v2.device-key-bundle
flora.fscp.v2.account-device-binding
flora.messaging.envelope-signature.v2
flora.messaging.group-envelope-signature.v2
flora.messaging.chat-organizer-signature.v2
```

---

## 9. Safety number v2

**Входы:** `keyEpochId`, `conversationUuid`, account identity public keys обоих участников (`Ed25519` + `ML-DSA-65`).

**Preimage (UTF-8, без BOM):**

```text
flora.fscp.v2.safety-number|<keyEpochId>|<conversationUuid>|<edLowB64u>|<edHighB64u>|<mlDsaLowB64u>|<mlDsaHighB64u>
```

Сортировка identities — по Ed25519 public key memcmp; при равенстве — по ML-DSA public key memcmp. ML-DSA public key в preimage берётся из той же identity, что и Ed25519, а не сортируется отдельно. Выход — lowercase hex `SHA-512(preimage)`, 128 символов.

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
          "conversationUuid": "uuid",
          "peerUserUuid": "uuid",
          "peerDeviceUuid": "uuid",
          "ratchetStateBase64Url": "..."
        }
      ]
    }
  ]
}
```

AAD:

```text
flora.messaging.key-backup.v2 | userUuid | backupRevision | backupKeyId | primaryKeyEpochId | epochSetRevision | epochSetHash | kdfSalt
```

**Backup coverage v2 (D11):** backup содержит root key, account identity private keys и 1:1 `conversationSessions`; group sender keys и organizer state **не входят**. Recovered device получает их redistribution от другого active device; если другого нет — групповая история/organizer теряются (accepted data-loss, [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3.1).

`epochSetHashBase64Url = b64u(SHA-256(canonicalJson(keyEpochs.map(e => ({ keyEpochId: e.keyEpochId, status: e.status, accountIdentityEd25519PublicKeyBase64Url: e.accountIdentityEd25519PublicKeyBase64Url, accountIdentityMlDsa65PublicKeyBase64Url: e.accountIdentityMlDsa65PublicKeyBase64Url })))))`; client проверяет hash после decrypt; сервер хранит opaque.

`ratchetStateBase64Url = b64u(UTF8(canonicalJson(state)))`, state:

```json
{
  "version": 2,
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

`skipped` ≤ `FSCP_V2_MAX_SKIPPED_KEYS`; один session ≤ 128 KiB; `b64u32` — 32-byte base64url без padding.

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

- 24 слова = 256-битная entropy + 8-битный checksum SHA-256; wordlist — BIP39 English, 2048 слов, id `flora-recovery-en-v2`; данные `recovery_wordlist_en_v1` переиспользуются. RU wordlist `flora-recovery-ru-v2` не вводится (D10).
- AAD: `flora.messaging.recovery-backup.v2 | userUuid | recoveryRevision | recoveryKeyId | primaryKeyEpochId | epochSetRevision | epochSetHash | recoverySalt`.
- Recovery KDF: `Argon2id` 64 MiB / 4 / 1; параметры не снижать.
- v1 backup (12 слов, `version:1`) **не читается**; UI показывает `Не удалось расшифровать`. v1 recovery phrase не принимается.
- Backup v2 limit — 4 MiB; per epoch ≤ 2 MiB; conversation session ≤ 128 KiB.

### 10.3. Server

Сервер принимает только `version: 2`/`backupFormatVersion: 2`/`recoveryFormatVersion: 2`, проверяет KDF metadata, размеры и AAD-поля; не хранит recovery verifier. `PUT .../key-backup` v1 отклоняется кодом `messaging.e2e.key_backup.unsupported_version`.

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
- Chunk size — 64 KiB; каждая chunk аутентифицируется; final tag обязателен.
- `messageKey`/`bodyKey` не переиспользуются как file key.
- v1 `AES-GCM` descriptor **не читается**; v1 media retired.
- Сервер хранит encrypted object; plaintext media байты не видит.

---

## 12. Groups v2 — sender keys

`fscpg2:` + base64url(JSON). Максимум 128 участников; MLS для больших групп — v2.1, не FCS-2.

### 12.1. Sender key

Каждый sender device имеет `senderKeyId = UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, groupUuid + "|" + senderUserUuid + "|" + senderDeviceUuid + "|" + keyEpochId + "|" + generation)`, 32-byte `chainKey`, `iteration` (u32) и `generation` (u32). Sender key распределяется участникам через 1:1 FCS-2 сообщение с plaintext:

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

Новый участник получает sender keys от существующего участника. 1:1 distribution message обязан иметь `senderUserUuid`/`senderDeviceUuid`, равные отправителю 1:1 envelope; получатель отклоняет несовпадение; `senderSigningPublicKey` должен совпадать с registry. При удалении участника/устройства — ротация sender keys; старые ключи не переиспользуются.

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

### 12.3. Server

Сервер проверяет: `fscpg2:`/форма/лимиты; `senderUserUuid` — активный участник; `senderDeviceUuid` — активное устройство; `senderKeyId` == UUIDv5(groupUuid, senderUserUuid, senderDeviceUuid, keyEpochId, senderKeyGeneration); `iteration` уникален для `(senderKeyId, iteration)`; подпись; `senderSigningPublicKey` совпадает с registry устройства; лимит 128. Payload не расшифровывается. Per-recipient ML-KEM в группе запрещён.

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

- `stateKey = random(32)`; body XChaCha20-Poly1305; `stateKey` заворачивается на **каждое** активное устройство владельца: `ss = X25519(ephemeral, device.signedPreKeyDh)`, `(ss_kem, ct) = ML-KEM-768.Encaps(device.signedPreKeyMlKem)`, `wrapKey = HKDF-SHA-256(salt, ss || ss_kem, info=AAD)`.
- AAD body: `flora.messaging.chat-organizer.v2 | ownerUserUuid | keyEpochId | revision | updatedAt`.
- AAD key: `flora.messaging.chat-organizer-key-envelope.v2 | ownerUserUuid | keyEpochId | revision | recipientDeviceUuid | recipientDeviceKeyId`.
- `revision` монотонный; сервер принимает только `stored + 1` (409 при гонке).
- Подпись гибридная, домен `flora.messaging.chat-organizer-signature.v2`. Сервер payload не читает.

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

- Installation key — гибрид `X25519 + ML-KEM-768`; public halves — `UserDeviceKey` v2 `previewKey`; `recipientPreviewKeyId` совпадает с `previewKey.keyId` active bundle; сервер проверяет bundle; rotation — новый `keyId`; старые preview истекают ≤ 24 ч; private halves only in native secure storage.
- `wrapKey = HKDF-SHA-256(salt, ss_x25519 || ss_mlkem, info=AAD)`, body XChaCha20-Poly1305.
- Plaintext: `{ "preview": string, "kind": "text|photo|voice|video|mixed", "pad": string }`; ≤120 Unicode code points; buckets 128/256/512/768 B.
- AAD: `flora.notifications.message-preview.v2 | previewId | wireMessageUuid | wireSha256Base64Url | conversationUuid | senderUserUuid | recipientUserUuid | recipientInstallationUuid | recipientPreviewKeyId | issuedAt | expiresAt`.
- `wireSha256Base64Url = b64u(SHA-256(exact UTF-8 fscp2 wire))`; сервер сверяет digest, `wireMessageUuid`, участников и sender signing key.
- Подпись гибридная; TTL ≤ 24 ч; wire ≤ 12 KiB. Ошибка/stale/oversized — generic push, сообщение не блокируется.

---

## 15. Franking v2

- `frankingKey = random(32)` per message; передаётся получателю **внутри** body (`frankingKeyBase64Url`).
- `commitInput`:
  ```text
  flora.fscp.franking.v2 | conversationUuid | messageUuid | senderUserUuid |
  senderDeviceUuid | receiverUserUuid | createdAt | base64url(SHA-256(plaintextUtf8))
  ```
- `frankTag = HMAC-SHA-256(frankingKey, commitInput)`; `frankTagBase64Url` — top-level поле конверта, входит в canonical JSON и AAD тела.
- Серверная квитанция: `receiptPayload` домен `flora.fscp.franking-receipt.v2`, подпись гибридная (Ed25519 + ML-DSA-65) ключом сервера; сервер видит только тег.
- Жалоба/ disclosure: `flora.fscp.franking-wrap.v2`; bundle — до 20 независимых кортежей.
- Franking optional в v2; при включённой политике (`emitFrankTag`) сервер отклоняет untagged send. v1.1 wire retired.

---

## 16. Ошибки

- Пользовательский текст: `Не удалось расшифровать` (exact).
- v1-wire, неизвестный suite, missing key, несовпадение подписи, ratchet failure → этот текст.
- Серверный send v1/unknown suite → HTTP `400`, `code = "messaging.e2e.wire.unsupported_suite"`; запись не создаётся.
- Серверный read возвращает opaque wire; клиент не различает v1/v2.
- Raw libsodium/English errors не выводятся.

Клиентские категории:

- `envelope_rejected`: `not_fscp_wire`, `malformed_envelope`, `signature_missing`, `signature_invalid`, `no_recipient_entry`, `malformed_plaintext` — сессию не трогает;
- `key_mismatch_suspect`: `key_unwrap_failed`, `body_decrypt_failed` — накапливается; 3 подряд → `compromised_local`; успешный decrypt сбрасывает.

---

## 17. Vectors и гейты

Обязательные векторы:

- FIPS 203/204 KAT: ML-KEM-768 encaps/decaps, ML-DSA-65 sign/verify;
- `fscp_v2_pqxdh_transcript`: полный handshake A→B с промежуточными значениями;
- `fscp_v2_message_transcript`: body, recipient wraps, canonical, hybrid signature, `fscp2:` wire;
- `fscp_v2_ratchet`: N шагов, out-of-order, skipped keys, PN/N;
- `fscp_v2_backup`/`fscp_v2_recovery`: 24 слова, PQ private keys, AAD;
- `fscp_v2_media`: STREAM header/chunks/final;
- `fscp_v2_group`: sender key distribution + group message + rotation;
- `fscp_v2_organizer`, `fscp_v2_preview`, `fscp_v2_franking`;
- негативы: implicit rejection ML-KEM, подмена `ct`/`pk`, downgrade `fscp1:`, одна из подписей неверна, cross-account envelope swap, ratchet jump > limit, replay `(senderKeyId, iteration)`.

Требования:

- две независимые реализации: production Rust + independent test-only Python harness; differential обязателен; TS implementation не обязательна после `P6-3a`;
- внешний аудит комбинера, ratchet, композиции подписи, backup и recovery;
- canary: decrypt-failure rate, security events; initial cutover has no wire rollback (no v2 predecessor); canary abort = stop rollout, keep v2-only, fix forward; v1 fallback not restored (D12);
- `documents/test-vectors/**` — regenerate-only; v2-векторы не редактируются руками.

---

## 18. Свойства и ограничения

**Даёт:** PQ-гибридный handshake и подписи; HNDL-защита будущих сообщений; FS/PCS через Double Ratchet (классический DH ratchet); аутентификация устройства через account identity binding; safety number v2; 24-словная recovery; XChaCha media; sender keys для групп.

**Не даёт:** PQ-ratchet (v2.1); key transparency (v2.1) — активный сервер по-прежнему может подменить bundle, пока safety number OOB/TOFU не сверен; защиту метаданных (кто/когда/размер); защиту скомпрометированного устройства; восстановление v1-истории/backup (retired).

**Self-copy:** отправляющее устройство хранит `bodyKey` локально; если self-entry не был включён и локальное состояние потеряно, собственные отправленные сообщения могут быть нечитаемы. Key backup восстанавливает ratchet state, но не per-message `bodyKey`.

**Backup coverage (D11):** group sender keys и organizer state не входят в backup v2; recovery требует другого active device для redistribution, иначе потеря принимается.

**External audit** — обязательный гейт. До аудита FCS-2 не объявляется production-ready.

---

## 19. Ссылки

- [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md) — FCS-2 suite.
- [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) — FCS-2 only cutover, v1 retirement.
- [`fscp_v1_historical.md`](fscp_v1_historical.md) — v1 archive.
- [`e2e_security.md`](e2e_security.md) — epochs, backup, recovery, devices.
- [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) — `FCS2-0`.
- [`implementation_plan.md`](../plan/implementation_plan.md) §10A — `P-FCS2`.
