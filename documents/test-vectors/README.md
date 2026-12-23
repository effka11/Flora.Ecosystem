# Test vectors (FSCP / E2E)

Машиночитаемые golden-векторы для **FSCP v1.0** и аддитивной дельты **v1.1 (franking)** — см. [security/fscp.md](../security/fscp.md) §Test vectors. Платформенные векторы (backup, unlock, device) — [e2e_security.md](../security/e2e_security.md).

Кросс-языковые векторы паритета бэкенда (UUID, JWT, Argon2id) — [backend-parity/](backend-parity/README.md): исторический эталон C# (Фаза 5 снята), файлы **заморожены**; живые consumers — Rust `backend/tests/parity` (+ TS `deriveIds` для uuid).

Векторы FIRA (скореры четырёх компонентов + постобработка FIRA-F; [fira.md](../fira/fira.md) §15) — `fira/`: `fira-f-scorer-v1.json`, `fira-f-postprocessing-v1.json`, `fira-c-scorer-v1.json`, `fira-p-scorer-v1.json`, `fira-m-scorer-v1.json`. Исторический эталон — C# (снят с Фазой 5); файлы **заморожены**, `scripts/generate_golden_vectors.ps1` регенерацию не выполняет. Живой consumer — Rust `backend/tests/parity/tests/fira_vectors.rs`.



## Файлы (v1.0)

| Файл | Vector id | Назначение |
| --- | --- | --- |
| [fscp-rke-wrap-key-v1.json](fscp-rke-wrap-key-v1.json) | `fscp_rke_wrap_key_v1_success` | X25519 + HKDF (RFC 5869, SHA-256, info=AAD) + XChaCha20-Poly1305 **IETF** (libsodium) для unwrap 32-байтового `messageKey` |
| [fingerprint-v1.json](fingerprint-v1.json) | `fingerprint_v1_success` | Safety number 1:1: SHA-256 от UTF-8 preimage (см. [security/fscp.md](../security/fscp.md) §Safety number) |
| [fscp-wire-validator-v1.json](fscp-wire-validator-v1.json) | `fscp_wire_validator_v1` | Серверная структурная валидация FSCP wire: позитив + негативы с точными строками ошибок (исторический эталон C# `FscpWireEnvelopeValidator`; форма заморожена — architecture.md §4.4; consumer — Rust `fscp_wire_vectors.rs`) |
| [fscp-message-transcript-v1.json](fscp-message-transcript-v1.json) | `fscp_message_transcript_v1` | **Полный транскрипт** сообщения: plaintext (unicode) → body AEAD → RKE → canonical JSON → Ed25519 → `fscp1:`-wire со всеми промежуточными значениями + варианты `signature_tampered` / `legacy_unsigned` |
| [franking-v1.json](franking-v1.json) | `fscp_franking_v1` | Message franking ([fscp/franking.md](../security/franking.md)): commit → HMAC-тег → квитанция → verify жюри + негативы; франкуется сообщение транскрипт-вектора |

## Файлы (v1.1 franking)

| Файл | Vector id | Назначение |
| --- | --- | --- |
| [fscp-franking-wire-v1_1.json](fscp-franking-wire-v1_1.json) | `fscp_franking_wire_v1_1` | Wire-дельта v1.1: Algorithm A (commit/HMAC/AAD `message.v1_1`) + recorded tagged `fscp1:` (roundtrip, подмена тега); регенерация `npm run generate:franking-wire-v1-1-vector --workspace=@flora/fscp` |
| [fscp-franking-disclosure-bundle-v2.json](fscp-franking-disclosure-bundle-v2.json) | `fscp_franking_disclosure_bundle_v2` | Канонические байты кортежа раскрытия v1 + bundle/wrap v2; регенерация `npm run generate:franking-disclosure-bundle-v2-vector --workspace=@flora/fscp` |

Consumer-тесты (обязательны, см. правила ниже): TS `@flora/fscp` — [`products/fscp/ts/src/golden_vectors.test.ts`](../../products/fscp/ts/src/golden_vectors.test.ts), `transcript_vector.test.ts`, `franking_vector.test.ts`, `franking_wire_vector_v1_1.test.ts`, `franking_disclosure_bundle_vector.test.ts`; Rust — `backend/tests/parity/tests/fscp_wire_vectors.rs`, `fscp_client_crypto_vectors.rs`, `fscp_transcript_vectors.rs`, `fscp_franking_vectors.rs`, `fscp_franking_wire_v1_1.rs` (RustCrypto + ed25519-dalek + canonical JSON `backend/tests/parity/src/canonical_json.rs`). C#-consumer `tests/Flora.GoldenVectors/*` снят с Фазой 5; текущий CI — `npm run test` / `cargo test`.

## Файлы (FCS-2 v2)

| Файл | Vector id | Назначение |
| --- | --- | --- |
| [fscp_v2_wire_validator_v1.json](fscp_v2_wire_validator_v1.json) | `fscp_v2_wire_validator_v1` | Серверная последовательность §7 FCS-2: 56 замороженных кейсов (`valid_baseline` + негативы: dual-wire, prefix/version/base64url/JSON, canonical-числа, лимиты, recipients, freshness, replay, lease, подписи), фикстуры registry/epoch/lease/stored send (F0–F18) и ожидания — только `{httpStatus, code}` из [fscp_v2.md](../security/fscp_v2.md) §16. Independent harness — `tools/fscp_harness/wire_validator.py`; writer — `_gen_fscp_v2_wire_validator_v1.py` |

## Регенерация

`fscp-rke-wrap-key-v1.json`, `fscp-message-transcript-v1.json` и `franking-v1.json` — из каталога `documents/test-vectors/` (нужны `cryptography`, `PyNaCl`; franking читает транскрипт — порядок важен):

```bash
python _gen_fscp_rke_v1.py
python _gen_fscp_message_transcript_v1.py
python _gen_fscp_franking_v1.py
```

`fscp_v2_wire_validator_v1.json` — из независимого harness (`tools/fscp_harness`; детерминированные seeds, повторный запуск обязан дать идентичный JSON):

```bash
python documents/test-vectors/_gen_fscp_v2_wire_validator_v1.py
```

`fscp-wire-validator-v1.json` и `backend-parity/*` — **заморожены** (исторически из C#-эталона; `scripts/generate_golden_vectors.ps1` снят с Фазой 5 и сразу выходит с ошибкой).

`fscp-franking-wire-v1_1.json` и `fscp-franking-disclosure-bundle-v2.json` — из `@flora/fscp` (детерминированные генераторы; повторный запуск обязан дать идентичный JSON):

```bash
npm run generate:franking-wire-v1-1-vector --workspace=@flora/fscp
npm run generate:franking-disclosure-bundle-v2-vector --workspace=@flora/fscp
```

Генераторы детерминированы: повторный запуск перезаписывает JSON **идентичным** содержимым при неизменных алгоритмах.

## Правила для будущих векторов

- поле `protocolVersion` / `fscpProtocolVersion` в каждом файле;
- base64url **без padding**;
- для строк AAD — **байт-в-байт** совпадение с нормативным текстом в [security/fscp.md](../security/fscp.md);
- негативные векторы — отдельные файлы с полем `expectedError`;
- каждый вектор **обязан** иметь consumer-тест (клиент + сервер), иначе compliance-пункт не выполнен — см. [security/fscp.md](../security/fscp.md) §Test vectors «требование потребления». Файлы здесь — regenerate-only (не редактировать руками).

Ссылки: [security/fscp.md](../security/fscp.md), [e2e_security.md](../security/e2e_security.md).
