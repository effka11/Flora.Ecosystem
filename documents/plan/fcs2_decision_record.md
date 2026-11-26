# FCS2-0 — FCS-2 only transition (decision record)

**Статус:** accepted by user directive 2026-11-26; **`FCS2-G0` docs complete 2026-11-26 — independent review 2026-11-26: blocked; spec closure (`FCS2-1`) required; D10–D12 recorded**; signature-компонент waived по решению 2026-11-22 («signatures not required»), подтверждённому 2026-11-26. Имена и даты подписей не выдумываются.

**Дата:** 2026-11-26.
**Scope:** Flora.Ecosystem, этап `P-FCS2` ([`implementation_plan.md`](implementation_plan.md) §10A).
**Владельцы:** product owner — решение; FSCP owner + security + architect — v2-спека, crypto, аудит; web/mobile/client leads — error/UX и клиенты; plan owner — tracking.

---

## 1. Решение

| ID | Решение | Следствие |
| --- | --- | --- |
| D1 | Единственный production suite — `FCS-2` ([`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md)). `FCS-1` выводится из эксплуатации. | v1 не является fallback и не получает новых сообщений после cutover |
| D2 | v1 write и v1 read удаляются **атомарно** на `FCS2-G2`: без dual-read, dual-write, compatibility shims и feature-флага «вернуть v1». | Один cut; откат — только на предыдущий v2 suite, не на v1 |
| D3 | v1-wire, неизвестный suite, отсутствующий ключ и клиент без v2 → единая ошибка `Не удалось расшифровать`. | v1-сообщение не становится plaintext и не мигрирует |
| D4 | v1-история, v1-backup и v1-media **не мигрируют**; их потеря принимается. | Data-loss acceptance — §3; экспорт/миграция не предусмотрены |
| D5 | Исторический v1 сохраняется только как документ [`fscp_v1_historical.md`](../security/fscp_v1_historical.md) и frozen test vectors. | Runtime не читает v1-векторы и v1-код |
| D6 | Нормативные документы, обещающие v1-read, отменяются для этого проекта. | [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) — accepted; supersedes `ADR-21` §5.2/§5.5; accepted ADR не редактируется — §4 |
| D7 | `P-FCS2` не блокирует P7 и не является entry/exit-гейтом P7. | P7 может закрыться раньше; file-level sync — §5 |
| D8 | Код FCS-2 не пишется до `FCS2-G0`; cutover — только после `FCS2-G2` (внешний аудит + canary). | Гейты — §6 |
| D9 | Оценка FCS-2 — `TBD`; строка заведена в `estimates.md` (`P-FCS2`). | Выдуманных чисел нет |
| D10 | Recovery v2 wordlist — **English BIP39 2048 words**, id `flora-recovery-en-v2`; 24 слова = 256-bit entropy + 8-bit SHA-256 checksum. | RU wordlist `flora-recovery-ru-v2` не вводится; данные существующего `recovery_wordlist_en_v1` переиспользуются |
| D11 | v2 backup coverage — **group sender keys/organizer state не входят** в backup v2; recovered device получает их redistribution от другого active device; если другого нет — потеря принимается. | Accepted data-loss; запись в `fscp_v2.md` §10.1/§18 |
| D12 | Initial FCS-2 cutover — **no wire rollback**: предыдущего v2 suite нет; canary abort = остановить rollout, остаться на v2-only, fix forward; v1 fallback не возвращается. | Rollback/abort policy записан; уточняет `ADR-26` §2.2 для первого v2-cutover; data-loss acceptance покрывает |

**Детали v2-байтов:** [`fscp_v2.md`](../security/fscp_v2.md) (`FCS2-1`).

---

## 2. Контракт ошибки

- **Пользовательский текст:** `Не удалось расшифровать` — exact, без скобок и периода; один canonical constant на клиент.
- **Текущие места:** web — `apps/web/app/(dashboard)/messages/page.tsx`, `thread_open_snapshot.ts`, `use_thread_decrypt.ts`; mobile — `apps/mobile/components/messages/chat_message_bubble.tsx`, `conversation_list_row.tsx`, `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`; Rust — `products/flora_client/crates/flora_client_chat/src/group_preview.rs`.
- **Сервер, send:** v1/unknown suite → HTTP `400`, body `{ "code": "messaging.e2e.wire.unsupported_suite", "error": "..." }`; запись не создаётся. Код вводится в `FCS2-5`; в текущем v1-коде его нет.
- **Сервер, read:** ciphertext возвращается как opaque; сервер не расшифровывает и не различает v1/v2. Клиент показывает canonical text.
- **Тесты:** exact-string в web/mobile; server code test; v1-сообщение, unknown suite, missing key и raw libsodium/English error → один и тот же текст; raw-ошибки не утекают.

---

## 3. Data-loss acceptance

Принимается потеря следующих v1-данных; они остаются нечитаемыми после `FCS2-G2`:

| Данные | Что теряется |
| --- | --- |
| DM-сообщения | v1 ciphertext и обе dual-wire копии; безопасного plaintext-экспорта нет |
| Групповые сообщения | `fscpg1:` история; per-recipient RKE v1 |
| Органайзер | `fscporg1:` blob (папки/архив/mute); v1 stateKey |
| Key backup / recovery backup | v1 encrypted backup, root key/epoch identity/conversation keys; 12-словная recovery v1 |
| Media | v1 `AES-GCM` descriptor и file keys |
| Franking | v1/v1.1 `frankTag`, receipts и disclosure-кортежи |
| Локальные кэши | sealed vault/IndexedDB/session caches с v1-ключевым материалом |
| Dev/test data | все v1-сообщения и backup в стендах |

**Условия:**

- миграция, экспорт и «ключ поддержки» не создаются;
- серверные строки могут оставаться в хранилище как opaque; автоматическое удаление не входит в `P-FCS2` и требует отдельного destructive-action approval оператора;
- потеря принимается как product decision; это не ошибка реализации и не повод оставлять v1-read.

### 3.1. v2 recovery data-loss acceptance (D11)

Принимается потеря следующих **v2**-данных при восстановлении только из `UserE2EKeyBackup v2`:

| Данные | Что теряется |
| --- | --- |
| Group sender keys | не входят в backup v2; recovered device получает их redistribution от другого active device; если другого нет — групповая история нечитаема |
| Organizer state | не входит в backup v2; recovered device пересобирает его с другого active device/UX; иначе папки/архив/mute теряются |

**Условия:**

- redistribution от другого active device — единственный путь восстановления group sender keys/organizer;
- если другого active device нет, потеря принимается как product decision;
- миграция, экспорт и «ключ поддержки» не создаются; v1-read не возвращается.

---

## 4. Нормативные последствия

`ADR-21` §5.2 и [`fscp.md`](../security/fscp.md) §v2 требуют, чтобы v1-история оставалась читаемой. Для этого проекта директива 2026-11-26 это отменяет.

Синхронизировано 2026-11-26:

| Документ | Что изменено |
| --- | --- |
| `ADR-21` | [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) — accepted; supersedes §5.2/§5.5 v1-read clause; accepted ADR не редактируется |
| [`fscp_v2.md`](../security/fscp_v2.md) | Нормативная FCS-2 v2-спека (FCS2-1) |
| [`fscp.md`](../security/fscp.md) | Historical v1 reference; v1-read/rollback clauses superseded |
| [`next_architecture.md`](../../next_architecture.md) §8.4 | FCS-2 — не «после rev 21.3», а `P-FCS2`; v1 read/write cut |
| [`status_matrix.md`](status_matrix.md) | Горизонт `v2 audit/gate` → `P-FCS2` gates |
| [`target_summary.md`](target_summary.md) | FCS-2 target и v1 cut |
| [`estimates.md`](estimates.md) | Строка FCS-2 `TBD` |
| [`e2e_security.md`](../security/e2e_security.md) | Убрать обещание v1-read/rollback на v1; data-loss acceptance |
| [`groups_and_organizer.md`](../security/groups_and_organizer.md), [`franking.md`](../security/franking.md) | v1/v1.1 — historical; v2 group sender keys и franking — [`fscp_v2.md`](../security/fscp_v2.md) |
| [`legacy_state_migration.md`](../security/legacy_state_migration.md) | v1 legacy import больше не является target; v1 state discard |

**Sync status 2026-11-26:** все документы таблицы обновлены; запись — `implementation_plan.md` §10A.4 и `status_matrix.md`. `FCS2-G0` docs complete; independent review pending.

---

## 5. Совместимость с P7

- `FCS2-0`/`FCS2-1` — docs-only; могут идти параллельно P7.
- Изменения в `flora-client-fscp`/`flora-client-native` — после закрытия `P7-1a-2` или через sequential patch + integration gate.
- UI/bridge/ABI — после `P7-1a-2`/`P7-4b` или explicit handoff; до этого bridge schema/ABI принадлежит P7. FCS2 добавляет v2-поля аддитивно.
- Фасад `NativeFscpFacade` (`resolve`/`sync`/`backup`/`lifecycle`) переиспользуется; FCS2 меняет crypto/wire за фасадом, не ломая ABI.
- P7 exit checklist не содержит `P-FCS2`; `P-FCS2` cutover не является P7 gate.

---

## 6. Гейты

| Гейт | Условие | Что закрывает |
| --- | --- | --- |
| `FCS2-G0` | **docs complete 2026-11-26; independent FSCP/security/architect review pending:** record + [`fscp_v2.md`](../security/fscp_v2.md) + [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) + doc sync + data-loss acceptance + error contract + [`fscp_v1_historical.md`](../security/fscp_v1_historical.md) | Начало кода FCS-2 (FCS2-2) после review |
| `FCS2-G1` | `FCS2-2`…`FCS2-6`: crypto/vectors/clients/server/cleanup; KAT/negative/differential; no v1 runtime symbols | Пакет для аудита |
| `FCS2-G2` | `FCS2-7`: внешний аудит; canary; атомарный cutover; v1 code/validators/flags удалены; exact error E2E | v2-only production; v1 retired |

**Cutover не объявляется агентом.** Production release/canary — оператор после неформальных тестов (директива 2026-11-26).

---

## 7. Открытые пункты

- `FCS2-2`…`FCS2-6`: crypto core, keys/backup/recovery, media/groups/organizer/preview/franking, clients/server, vectors/cleanup.
- Внешний аудит комбинера, ratchet, подписи, backup и recovery (`FCS2-G2`).
- Серверный код `messaging.e2e.wire.unsupported_suite` и exact-string тесты.
- Унификация ошибки в web/mobile/Rust; удаление raw libsodium/English-утечек.
- Групповой sender-key implementation/MLS v2.1; per-recipient ML-KEM запрещён.
- Оценка FCS-2 в `estimates.md` (`TBD`).

---

## 8. Запись и evidence

- Директива пользователя 2026-11-26: FCS-2 only; v1 write/read cut; потеря v1-истории/backup принимается; P7 не блокируется.
- План: [`implementation_plan.md`](implementation_plan.md) §10A.
- ADR: [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md).
- Нормативная v2-спека: [`fscp_v2.md`](../security/fscp_v2.md).
- Исторический архив: [`fscp_v1_historical.md`](../security/fscp_v1_historical.md).
- Signature-компонент: waived 2026-11-22, re-affirmed 2026-11-26; имена/даты не выдумываются ([`human_gates_closure.md`](human_gates_closure.md) §1).
- Решения 2026-11-26: D10 — EN BIP39 wordlist `flora-recovery-en-v2`; D11 — v2 backup coverage loss accepted; D12 — initial cutover no-wire-rollback.
- **Не объявлено:** v1 cutover выполнен, внешний аудит пройден, production release выполнен. Это future gates.
