# ADR-26 — FCS-2 only cutover: v1 write/read removal

**Статус:** `accepted` (2026-11-26, user directive; signature-компонент waived по решению 2026-11-22, подтверждённому 2026-11-26); errata 2026-11-27 — §5 G1 row aligned with §2.2/D15 (M44).

**Связи:** уточняет [`ADR-21`](adr_21_crypto_suite_pq_migration.md) и заменяет его v1-read clause; не отменяет остальные решения ADR-21. План — [`implementation_plan.md`](../plan/implementation_plan.md) §10A (`P-FCS2`); decision record — [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md).

---

## 1. Контекст

`ADR-21` (accepted 2026-11-11) зафиксировал `FCS-2` как целевой v2 suite и оставил `FCS-1` читаемым: v2-клиент должен был читать v1-историю, v1 backup/media — оставаться read-only. План rev 21.3 держал FCS-2 отдельной программой после target; Stage 1/2A/2B и Mobile шли на FCS-1.

Директива пользователя 2026-11-26 меняет продуктовую границу:

- пользователей почти нет, production-истории v1 нет;
- v1-read и v1-compat — постоянная стоимость и источник ветвлений;
- HNDL-риск для v1-сообщений всё равно не исправляется миграцией;
- проще один атомарный cut на FCS-2, чем dual-stack и миграция.

---

## 2. Решение

1. **FCS-2 — единственный suite** для новых сообщений после cutover. `FCS-1` выводится из эксплуатации.
2. **v1 write и v1 read удаляются атомарно** на гейте `FCS2-G2`:
   - новые сообщения — только `fscp2:`;
   - v1-отправка отклоняется сервером;
   - v1-wire не парсится и не расшифровывается;
   - dual-read, dual-write, fallback и v1-compat shims не создаются;
   - откат — только на предыдущий v2 suite, не на v1.
3. **v1-история, backup, media, groups, organizer, preview и franking v1.1 не мигрируют** и остаются нечитаемыми. Data-loss acceptance — [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) §3.
4. **Единая ошибка:** v1-wire, неизвестный suite, missing key и клиент без v2 → `Не удалось расшифровать`. Серверный send v1/unknown suite → `messaging.e2e.wire.unsupported_suite`.
5. **Исторический артефакт:** [`fscp_v1_historical.md`](../security/fscp_v1_historical.md). Runtime его не читает; v1-векторы frozen.
6. **Нормативная v2-спека:** [`fscp_v2.md`](../security/fscp_v2.md) — wire, PQXDH, Double Ratchet, hybrid signatures, backup/recovery, media, groups, organizer, preview, franking.
7. **Границы ADR-21 сохраняются:** `X25519 + ML-KEM-768`, `Ed25519 + ML-DSA-65`, `XChaCha20-Poly1305`, `Argon2id`, 24 слова, `SHA-512` safety number, sender keys/MLS для групп, `FCS-2C` — optional future, AES-GCM — только web at-rest.
8. **P-FCS2 не блокирует P7:** отдельный этап; P7 exit не ждёт FCS-2; общие файлы — sequential patch после `P7-1a-2`.
9. **Код FCS-2 — только после `FCS2-G0`** (этот ADR + `fscp_v2.md` + sync + data-loss acceptance + error contract). Cutover — только после `FCS2-G2` (внешний аудит + canary).

---

## 3. Что заменяется в ADR-21

| ADR-21 | Статус после ADR-26 |
| --- | --- |
| §5.2 «v2 … v1 read-only» | **superseded:** v1 не read-only, а retired; v1 не читается |
| §5.5 «v1 читается, новые записи — только v2» | **superseded:** v1 backup/media/форматы не читаются |
| §4.2 «v2-клиент отклоняет v1 для новых сообщений; v1-история остаётся читаемой» | **уточнено:** v2 отклоняет v1 для всех операций; v1-история не читается |
| Остальные решения ADR-21 (suite, hybrid, KDF, media XChaCha, 24 слова, safety number, groups) | **действуют** |

`ADR-21` не редактируется: ADR-26 — отдельный superseding ADR для указанных пунктов.

---

## 4. Последствия

**Проще:**

- один wire и один crypto path; нет v1-parser/validators/backup/media readers;
- нет миграции и dual-stack; меньше поверхности для аудита;
- HNDL-защита будущих сообщений с первого дня FCS-2.

**Дороже:**

- v1-история/backup/media безвозвратно нечитаемы; data-loss acceptance обязателен;
- нужен внешний аудит гибрида, ratchet, подписи, backup и recovery;
- группы требуют sender keys; per-recipient ML-KEM запрещён; MLS для больших групп — v2.1;
- backup/recovery/media форматы v2 и 24-словный UX;
- WebCrypto не умеет ML-KEM/ML-DSA → wasm/PQ-реализация;
- v2 envelope больше (ML-KEM/ML-DSA), лимиты и бюджеты пересматриваются.

**Не делаем:**

- не оставляем v1-read «на всякий случай»;
- не вводим escrow/«ключ поддержки»;
- не делаем v1 fallback или downgrade;
- не объявляем production-ready до `FCS2-G2`.

---

## 5. Гейты

| Гейт | Условие |
| --- | --- |
| `FCS2-G0` | ADR-26 + `fscp_v2.md` + decision record + sync документов + data-loss acceptance + error contract + historical archive |
| `FCS2-G1` | crypto/vectors/clients/server/cleanup; KAT/negative/differential; no v1 symbols в v2-модулях; v1 runtime removal — `FCS2-G2`/`FCS2-7a` (errata 2026-11-27, D15) |
| `FCS2-G2` | внешний аудит; canary; атомарный cutover; v1 code/validators/flags удалены; exact error E2E |

---

## 6. Ссылки

- [`ADR-21`](adr_21_crypto_suite_pq_migration.md) — FCS-2 suite.
- [`fscp_v2.md`](../security/fscp_v2.md) — нормативная v2-спека.
- [`fscp_v1_historical.md`](../security/fscp_v1_historical.md) — v1 archive.
- [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) — `FCS2-0`.
- [`implementation_plan.md`](../plan/implementation_plan.md) §10A — `P-FCS2`.
