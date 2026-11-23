# ADR-05 — FSCP SoT: staged switch, gate, emergency path

- Статус: accepted
- Дата: 2026-11-10
- Ревизия: 2026-11-10 (revision 5 — модульная parity matrix: groups/key backup/device recovery/organizer/franking/notification preview)
- Владелец: владелец FSCP совместно с владельцем безопасности
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §8.2, §12, W1/W2c/W7b2; [`documents/security/groups_and_organizer.md`](../security/groups_and_organizer.md), [`documents/security/e2e_security.md`](../security/e2e_security.md)

## Контекст

Сегодня клиентский SoT FSCP — TypeScript (`products/fscp/ts`, ≈14,2k строк). Rust-крейты `fscp-core`/`fscp-crypto` покрывают серверную валидацию и часть крипто-примитивов; клиентского session FSM в Rust нет. Двойное сопровождение крипто и FSM — главный риск миграции: ошибка ratchet ведёт к повтору ключей/nonce.

Wire v1 и bootstrap-epoch заморожены ([`architecture.md`](../../architecture.md) §1.2). Публичный HTTP заморожен. Любое изменение wire — отдельное решение.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Переключить крипто и FSM на Rust одновременно | Короткое окно двойного сопровождения | Огромный blast radius; FSM ещё не проверен production |
| B. Поэтапно: крипто/canonical JSON — W2c, FSM — W7b2, с gate | Риск разделён; SoT меняется на проверенном этапе | Дольше dual maintenance; нужен строгий gate |
| C. Оставить TS SoT | Нет миграционного риска | Дубль FSCP, дрейф, отсутствие Rust-клиента |

## Решение

Принимается **вариант B**.

- **W1:** Rust `fscp-client` — parity-target, не SoT. `products/fscp/ts` остаётся SoT; изменения TS обязаны обновлять Rust-векторы. Parity matrix: `conversationSession`, `group`, `chatOrganizer`, `keyBackup`, `deviceRecovery`, `loginHandoff`, `unlockFlow`, `recoveryPhrase`, `syncOnLogin`, `frankingDisclosure`, `notificationPreview`; каждый модуль — vectors + property/negative tests, не только `*Vector.test.ts`.
- **W2c:** SoT **крипто, canonical JSON и wire-примитивов** переходит на Rust. TS использует Rust-векторы; TS-only изменения крипто запрещены.
- **W7b2:** первый production-потребитель Rust (Web, messages/chat). SoT клиентского FSM переходит на Rust; TS-клиент замораживается (только критические security-фиксы по правилу ниже).
- **W9d:** Mobile переходит на Rust; TS-клиент удаляется в W9e.

**Gate смены FSM SoT (W7b2):**

1. Все векторы и differential transcript (canonical JSON, Ed25519, RKE unwrap, ratchet step) зелёные; модульная parity matrix покрывает `conversationSession`, `group`, `chatOrganizer`, `keyBackup`, `deviceRecovery`, `loginHandoff`, `unlockFlow`, `recoveryPhrase`, `syncOnLogin`, `frankingDisclosure`, `notificationPreview`.
2. Property tests: нет повторного использования chain/message key и nonce; epoch/counter монотонны; replay/out-of-order отклоняются; decrypt идемпотентен; ratchet восстанавливается из storage; группы — fan-out/ростер/self-copy/AAD/лимит 128/removed member; key backup — revision/rollback/locked epoch/unlock-complete; device recovery — revoke/pending/approve/login handoff.
3. Fuzz: wire parser, canonical JSON, envelope validator, franking, group/organizer validator; нет panic/OOM.
4. Organizer: revision +1, 409, AAD; notification preview: негативы/лимиты.
5. Независимый security review композиции `fscp-client` + `fscp-crypto` + FFI; findings закрыты; threat model обновлён.
6. 30-дневный Web-canary с метриками decrypt failures/security events и rollback-флагом.

**Security-фикс:** сначала Rust + новые векторы, затем backport TS (если ещё жив); каждый backport требует вектора; TS-only крипто-фикс блокируется CI.

**Emergency (dual maintenance):** TS-hotfix разрешён, если уязвимость эксплуатируется или production TS затронут, а Rust ETA > 48 часов. Условия: approval security owner + incident ticket; минимальный патч без wire-изменений; Rust-вектор и parity-тест ≤ 5 рабочих дней; Rust-фикс ≤ 14 дней; CI-исключение timeboxed и tracked; post-incident review. Runbook — [`security.md`](../../security.md).

## Последствия

- Двойное сопровождение сохраняется до W9e; каждый backport требует вектора.
- CI блокирует TS-only крипто-изменения; emergency-исключение не снимает freeze, а фиксирует его срок.
- `fscp-client` остаётся I/O-free; транспорт подаёт Flora.Client.
- Exit criteria заморозки — W9e + квартальный differential-аудит до удаления TS-клиента.
- Серверный валидатор и `fscp-core` не меняют wire; изменение wire — отдельный ADR.

## Пересмотр

Триггеры: завершение W2c; готовность W7b2 gate; критическая уязвимость; второй production-потребитель FSM; завершение W9d. Дата пересмотра — перед W7b2 и перед W9e.
