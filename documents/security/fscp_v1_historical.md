# FSCP v1 — historical archive (retired target)

**Статус:** historical / frozen reference. Это не runtime-спецификация и не источник байтов для новых сообщений.

**Решение:** директива пользователя 2026-11-26 — [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) (`FCS2-0`).

**Cutover:** отдельный этап `P-FCS2`, гейт `FCS2-G2` ([`implementation_plan.md`](../plan/implementation_plan.md) §10A). До `FCS2-G2` v1 остаётся текущим runtime; после — v1 write/read отсутствуют.

**Канонический target:** `FCS-2` — нормативная спека [`fscp_v2.md`](fscp_v2.md) ([`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md), [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md)). Этот файл — единственный v1-артефакт, который сохраняется как исторический; [`fscp.md`](fscp.md) — v1 reference.

**Правило:** байты v1 не меняются; `documents/test-vectors/**` — regenerate-only; исторические векторы не потребляются runtime. Полные v1-разделы `fscp.md` доступны в git history после `FCS2-1`.

---

## 1. Назначение и происхождение

FSCP v1 (`FCS-1`) — первый production-протокол E2E-сообщений Flora: 1:1 DM, групповой конверт, органайзер чатов, key backup/recovery, notification preview и franking v1.1. Спецификация — [`fscp.md`](fscp.md) (v1-разделы), [`e2e_security.md`](e2e_security.md), [`groups_and_organizer.md`](groups_and_organizer.md), [`franking.md`](franking.md).

v1 заморожен `ADR-21`: байты не меняются, допустимы только security-фиксы, не ломающие wire. FCS-2 входит major bump v2. Директива 2026-11-26 отменяет для этого проекта v1 read-path: v1-история и backup не мигрируют.

---

## 2. DM wire

HTTP/API передаёт сообщение строкой:

```text
fscp1:<base64url(UTF-8 JSON MessageEnvelope)>
```

base64url — без padding. Внутри JSON:

```json
{
  "version": 1,
  "messageUuid": "uuid",
  "conversationUuid": "uuid",
  "keyEpochId": "uuid",
  "senderUserUuid": "uuid",
  "senderDeviceUuid": "uuid",
  "messageKeyId": "uuid-or-counter",
  "createdAt": "utc-iso8601",
  "ciphertextBase64Url": "...",
  "aead": {
    "name": "xchacha20-poly1305",
    "nonceBase64Url": "..."
  },
  "recipients": [
    {
      "userUuid": "uuid",
      "deviceUuid": "uuid",
      "recipientKeyEnvelope": {
        "version": 1,
        "algorithm": "x25519-hkdf-xchacha20poly1305",
        "ephemeralPublicKeyBase64Url": "...",
        "recipientAgreementPublicKeyId": "uuid",
        "preKeyId": null,
        "saltBase64Url": "...",
        "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "..." },
        "ciphertextBase64Url": "..."
      }
    }
  ],
  "senderSigningPublicKeyBase64Url": "...",
  "senderSignatureBase64Url": "..."
}
```

**Инварианты v1 (1:1):**

- `version = 1`; `keyEpochId` — bootstrap epoch;
- `recipients` — ровно два элемента: получатель и self-copy отправителя;
- legacy API-поля `encryptedForReceiver` и `encryptedForSender` содержат **одинаковую** строку `fscp1:…`;
- `senderUserUuid` совпадает с аутентифицированным отправителем;
- `conversationUuid` — детерминированный UUIDv5 DM из пары участников;
- `preKeyId` обязан быть `null`; non-null отклоняется.

**Bootstrap-константы:**

| Константа | Значение |
| --- | --- |
| `FSCP_BOOTSTRAP_KEY_EPOCH_ID` | `00000000-0000-4000-8000-000000000001` |
| `FSCP_BOOTSTRAP_DEVICE_UUID` | `00000000-0000-4000-8000-000000000002` (sentinel) |

**Plaintext тела** — блочная схема внутри AEAD: `{ type: "blocks", version: 1, blocks[], clientCreatedAt, replyTo? }`; `kind ∈ { text, voice, image, video }`. Legacy-форма `{ type: "text", body, clientCreatedAt }` принимается и нормализуется в один `text`-блок. Медиа-блоки несут `assetUuid` и `encryption { algorithm: "aes-gcm", keyBase64Url, nonceBase64Url }`, а не байты.

Перед AEAD plaintext дополняется top-level `"pad"` до фиксированных бакетов (шаг 256 Б до 4 КиБ, далее 1 КиБ), чтобы наружу утекал только номер бакета. Получатель игнорирует `pad`.

---

## 3. Криптографические примитивы

| Назначение | Примитив |
| --- | --- |
| Device agreement | `X25519` |
| KDF (RKE unwrap) | `HKDF` RFC 5869, `SHA-256` |
| AEAD тела и RKE | `XChaCha20-Poly1305` IETF (libsodium), nonce 24 байта |
| Подпись envelope | `Ed25519` (sender device signing key) |
| Fingerprint / safety number | `SHA-256` |
| Random | CSPRNG (WebCrypto / libsodium) |
| Password/recovery KDF | `Argon2id` |

`AES-GCM` на wire v1 запрещён как fallback. `AES-256-GCM` допускался только как at-rest примитив web `ClientStateEnvelope` (WebCrypto non-extractable).

---

## 4. Key agreement v1

Алгоритм `x25519-hkdf-xchacha20poly1305` выполняется независимо для каждой строки `recipients[]`:

1. Новый ephemeral X25519 на каждый RKE; `ephemeralPublicKeyBase64Url` — 32 байта. Повторное использование ephemeral для другого `messageUuid` или другой строки `recipients[]` запрещено.
2. `ss = X25519(ephemeral_private, recipient_agreement_public)`.
3. `PRK = HKDF-Extract(SHA-256, salt, ss)`; `wrapKey = HKDF-Expand(PRK, info=UTF8(AAD_recipient_line), L=32)`. Соль — 32 случайных байта на envelope.
4. XChaCha20-Poly1305 IETF, ключ `wrapKey`, nonce 24 байта, AAD = строка RKE; plaintext — ровно 32 байта `messageKey`.
5. Тело сообщения шифруется тем же `messageKey` со своим nonce и AAD.

**AAD тела:**

```text
flora.messaging.message.v1 | conversationUuid | keyEpochId | messageUuid | messageKeyId | senderUserUuid | senderDeviceUuid | createdAt
```

**AAD recipient key envelope:**

```text
flora.messaging.recipient-key-envelope.v1 | conversationUuid | keyEpochId | messageUuid | messageKeyId | senderUserUuid | senderDeviceUuid | recipientUserUuid | recipientDeviceUuid | recipientAgreementPublicKeyId
```

UUID в AAD — нижний регистр; разделитель — ` | `.

---

## 5. Algorithm A/B/C — краткая форма

**A. Отправитель (`buildFscpWireEnvelope`):** UUIDv7 для `messageUuid`/`messageKeyId`; `keyEpochId` = bootstrap; `conversationUuid` = UUIDv5; новый `messageKey` 32 байта; body AAD + паддинг + body AEAD; для каждого получателя (receiver + self-copy) новый ephemeral, salt, nonce и RKE; `recipients` сортируются по `(userUuid, deviceUuid)`; canonical JSON без подписи; Ed25519-подпись; `fscp1:` + base64url.

**B. Получатель (`decryptFscpWireEnvelope`):** префикс → JSON → проверка Ed25519-подписи по `senderSigningPublicKeyBase64Url` (конверт без ключа/подписи отклоняется по умолчанию; `allowUnsignedLegacy` — только явный opt-in для доархивных сообщений); найти свою строку `recipients`; RKE unwrap → `messageKey`; body AEAD → plaintext; нормализация legacy text.

**C. Сервер (`try_validate_dual_wire`):** dual-wire equality; непусто; ≤ 200 000 символов; `fscp1:`; base64url → inner JSON ≤ 120 000 байт; `version == 1`; `senderUserUuid`; `conversationUuid == UUIDv5(sender, receiver)`; `keyEpochId == bootstrap`; ровно 2 recipients с составом `{sender, receiver}`; размеры ephemeral 32 B, salt 32 B, RKE nonce 24 B, RKE ciphertext ≥16 B; body ciphertext 16 B…64 KiB; `aead.name == "xchacha20-poly1305"`; `senderSigningPublicKeyBase64Url` 32 B и `senderSignatureBase64Url` 64 B; затем `verify_envelope_signature` (defense-in-depth, без расшифровки).

Сервер не расшифровывает payload и не логирует ciphertext целиком.

---

## 6. Canonical encoding и размеры

- canonical JSON с сортировкой ключей по UTF-16 code unit (для ASCII v1 эквивалентно байтам); массивы сохраняют порядок;
- UTF-8 без BOM; base64url без padding; даты ISO-8601 UTC;
- `recipients` сортируются до подписи; порядок закрепляется подписью клиента;
- неизвестные поля в strict mode — ошибка;
- подпись покрывает canonical-форму, а не байты wire; это известное ограничение v1.

| Объект | Лимит |
| --- | --- |
| Текст до шифрования | 20 KiB |
| Encrypted message body | 64 KiB |
| Один recipient envelope | 8 KiB |
| FSCP wire string | 200 000 символов |
| Inner JSON UTF-8 | 120 000 байт |

---

## 7. Signature model и пределы v1

Подпись Ed25519 даёт целостность конверта, но **не** аутентичность против активного сервера: получатель проверяет её ключом `senderSigningPublicKeyBase64Url`, встроенным в тот же конверт, а не доверенным epoch account identity. Сервер обязан проверять подпись, но это defense-in-depth, не замена клиентской проверки.

- **Гарантия v1:** «тот, кто собрал конверт, им же и подписал» + защита метаданных через AAD; защита от пассивной утечки БД и модификации в хранилище.
- **Чего v1 не даёт:** злонамеренный/скомпрометированный сервер может подменить пару (pk, подпись) и RKE; закрывается только device-key binding + safety number OOB + key transparency (v2.1).
- **Safety number v1:** `SHA-256` от `flora.fscp.v1.safety-number|<keyEpochId>|<conversationUuid>|<pkLowB64u>|<pkHighB64u>`; lowercase hex, 64 символа; OOB-сверка.
- **Forward secrecy:** новый `messageKey` и ephemeral на каждое сообщение дают лишь эфемерность RKE-обёртки; long-term agreement key переиспользуется. Полный FS/PCS — только Double Ratchet в v2.

---

## 8. Смежные v1-форматы

| Слой | v1-формат |
| --- | --- |
| Key backup | `UserE2EKeyBackup` `version: 1`; `Argon2id` (64 MiB / 3 / 1 desktop, 32 MiB mobile); `XChaCha20-Poly1305`; plaintext содержит root key, epoch account identity, conversation keys, ratchet state; AAD `flora.messaging.key-backup.v1 | …` |
| Recovery backup | `UserE2ERecoveryBackup` `version: 1`; 12 слов (~132 бита); `Argon2id` 64 MiB / 4 / 1; отдельные salt/revision/keyId; AAD `flora.messaging.recovery-backup.v1 | …` |
| Media | v1 `AES-GCM` descriptor: per-file key, `encryption { algorithm: "aes-gcm", keyBase64Url, nonceBase64Url }`; `messageKey` беседы не переиспользуется как file key |
| Groups | `fscpg1:`; per-recipient RKE на каждого активного участника (включая self-copy); до 128 recipients; Ed25519-подпись `flora.messaging.group-envelope-signature.v1`; отдельные AAD-домены `group-message.v1` / `group-recipient-key-envelope.v1`; неподписанные конверты отклоняются всегда |
| Organizer | `fscporg1:`; `stateKey` 32 байта → `XChaCha20-Poly1305`; `stateKey` завёрнут self-RKE на agreement key владельца; монотонный `revision` в AAD; Ed25519-подпись `flora.messaging.chat-organizer-signature.v1`; сервер payload не читает |
| Notification preview | `fscpnp1:`; per-installation X25519 → HKDF-SHA-256 → XChaCha20-Poly1305; Ed25519-подпись; TTL ≤ 24 ч; wire ≤ 2700 UTF-8 bytes; native хранит private key вне JS/server |
| Franking v1.1 | wire-дельта: `frankTagBase64Url` (HMAC-SHA-256, 32 B), `frankingKey` внутри plaintext, AAD тела `flora.messaging.message.v1_1` с тегом; эмиссия `emitFrankTag` по умолчанию выключена; `MessageEnvelope.version` остаётся 1, `preKeyId` — `null` |
| Device recovery | `DeviceToDeviceRecoveryEnvelope` v1: X25519 + HKDF + XChaCha20-Poly1305 + Ed25519; перенос root/conversation material между доверенными устройствами; golden `fscp-d2d-recovery-v1.json` |

---

## 9. Исторические test vectors

Каталог: [`documents/test-vectors/README.md`](../test-vectors/README.md). Все v1-векторы **frozen**, руками не редактируются; после cutover они не потребляются runtime.

| Vector id | Файл |
| --- | --- |
| `fscp_rke_wrap_key_v1_success` | [`fscp-rke-wrap-key-v1.json`](../test-vectors/fscp-rke-wrap-key-v1.json) |
| `fingerprint_v1_success` | [`fingerprint-v1.json`](../test-vectors/fingerprint-v1.json) |
| `fscp_wire_validator_v1` | [`fscp-wire-validator-v1.json`](../test-vectors/fscp-wire-validator-v1.json) |
| `fscp_message_transcript_v1` | [`fscp-message-transcript-v1.json`](../test-vectors/fscp-message-transcript-v1.json) |
| `fscp_franking_v1` | [`franking-v1.json`](../test-vectors/franking-v1.json) |
| `message_session_revoked_device_v1_failure` | [`fscp-revoked-device-v1.json`](../test-vectors/fscp-revoked-device-v1.json) |
| `device_to_device_recovery_envelope_v1` | [`fscp-d2d-recovery-v1.json`](../test-vectors/fscp-d2d-recovery-v1.json) |
| `fscp_franking_wire_v1_1` | [`fscp-franking-wire-v1_1.json`](../test-vectors/fscp-franking-wire-v1_1.json) |
| `fscp_franking_disclosure_bundle_v2` | [`fscp-franking-disclosure-bundle-v2.json`](../test-vectors/fscp-franking-disclosure-bundle-v2.json) |

`fscp_hybrid_kem_v2draft_v1` — v2-draft, не v1; хранился отдельно как вход FCS-2 (retired 2026-12-01: вектор, генератор и consumer-тесты удалены).

---

## 10. Вывод из эксплуатации и потеря данных

По директиве 2026-11-26 v1 write/read удаляются **атомарно** на `FCS2-G2`:

- новые сообщения — только v2; v1-отправка отклоняется сервером;
- v1-сообщения не разбираются; UI показывает `Не удалось расшифровать`;
- v1-история DM, групп, органайзера, key backup/recovery, media и franking-квитанций **не мигрирует** и остаётся нечитаемой;
- fallback, escrow, «ключ поддержки» и v1-compat shims не создаются;
- серверные строки могут оставаться в хранилище как opaque-данные; автоматическое удаление не входит в `P-FCS2` и требует отдельного destructive-action approval оператора.

Data-loss acceptance зафиксирован в [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md). Экспорт или миграция v1 не предусмотрены.

---

## 11. Поведение ошибки после cutover

- Канонический пользовательский текст: `Не удалось расшифровать` (exact, без скобок/периода).
- v1-wire, неизвестный suite, отсутствующий ключ и клиент без v2 → этот текст.
- Серверный send v1/unknown suite → HTTP `400`, `code = "messaging.e2e.wire.unsupported_suite"`; запись не создаётся. Код вводится в `FCS2-5`; в v1-коде его ещё нет.
- Сервер read возвращает ciphertext как opaque; расшифровка и различение v1/v2 — на клиенте.

---

## 12. Что не переносится в FCS-2

- `fscp1:` parser и v1 RKE/validators;
- `allowUnsignedLegacy` и любые downgrade-послабления;
- v1 backup/media readers;
- v1 `preKeyId=null` пути;
- v1 group/organizer/franking wire;
- v1 safety-number/verified state;
- v1 golden-векторы как runtime-контракт.

Переносятся только общие примитивы: `XChaCha20-Poly1305`, `HKDF-SHA-256`, `SHA-256` (wire transcript), `Argon2id`, CSPRNG и правила canonical JSON v2.

---

## 13. Ссылки

- [`fscp_v2.md`](fscp_v2.md) — нормативная FCS-2 v2-спека.
- [`fscp.md`](fscp.md) — v1 reference; v1-read/rollback clauses superseded.
- [`e2e_security.md`](e2e_security.md) — epochs, backup, recovery, устройства.
- [`groups_and_organizer.md`](groups_and_organizer.md) — FSCP-G/ORG v1.
- [`franking.md`](franking.md) — FSCP-FRANK v1.1.
- [`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md) — FCS-2 и заморозка v1.
- [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) — `FCS2-0`.
- [`implementation_plan.md`](../plan/implementation_plan.md) §10A — `P-FCS2`.
