# ADR-27 — FCS-2 mobile bootstrap: секретная граница bridge

- Статус: `accepted` (делегировано пользователем 2026-12-06; «выбирай как лучше»); часть «bootstrap остаётся web-only» (вариант C, §Решение п.2/п.6) `superseded by ADR-30` (2026-12-17); секретная граница bridge §6 сохраняется
- Дата: 2026-12-06
- Владелец: архитектор экосистемы + security review
- Связанные разделы: [`fscp_v2.md`](../security/fscp_v2.md) §3.5/§10; [`ffi_abi.md`](../security/ffi_abi.md) §1/§2.4/§6; [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) D30/D40; [`implementation_plan.md`](../plan/implementation_plan.md) `FCS2-5b`/`FCS2-7a`; [`adr_26_fcs2_only_cutover.md`](adr_26_fcs2_only_cutover.md)
- Не меняет: wire-формат FCS-2, серверные маршруты, ABI layout/версию конверта, правила `ffi_abi.md` §6 для state/events, поведение v1-команд до `FCS2-7a`

> **Superseded by [ADR-30](adr_30_fcs2_automatic_mobile_onboarding.md) (2026-12-17) в части mobile-first bootstrap.** `POST epochs` больше не web-only: mobile создаёт первую v2 primary epoch через bridge v10 `fscp.v2.bootstrapEpoch` (passphrase/private halves не пересекают bridge). Вариант C и §Решение п.2/п.6 заменены; §Решение п.1 (секретная граница) сохраняется.

## Контекст

`FCS2-5b` требует мобильного v2-пути. К текущему моменту мобильный слой умеет: material generation, directed sessions, send/receive, публичные device bundles (`fscp.v2.deviceBundles`), safety number и exact-wire retry. Не хватает первого шага — создания v2 primary epoch для существующего v1-аккаунта.

Web создаёт epoch через `POST /api/messaging/e2e/epochs`: kernel собирает `CreateEpochV2RequestDto`, включая account-identity ключи, `keyBackup` и подписи, а **backup passphrase** (D40) участвует в sealing бэкапа. Passphrase — пользовательский секрет; account-identity и device private halves — ключевой материал.

Ограничения:

- `ffi_abi.md` §6: bridge не несёт токенов, ключей и секретов в **state/events**; v1-команда `fscp.resolve` исторически принимает `accountPassword` в command payload (исключение ради восстановления v1).
- Приватные ключи не должны пересекать bridge ни в каком направлении.
- Мобильный bootstrap без passphrase невозможен: sealing бэкапа требует ключа, производного от passphrase, а private halves нужны для подписи account-identity binding.
- Серверный approve v2 (`POST .../devices/{deviceUuid}/approve`) требует подписи **активного** устройства той же эпохи; новая устройство не может одобрить само себя (D30).

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Native `fscp.v2.bootstrapEpoch`, passphrase в command payload | Mobile-first bootstrap; один слой | Расширяет секретную поверхность bridge; passphrase в DTO/логах/дампах; требует zeroize, аудита и отдельного security review; расходится с §6 |
| B. Host сам seal'ит backup | Секрет не идёт в native | Невозможно: account-identity private halves и sealing остаются в Rust; host не имеет ключей |
| C. Bootstrap остаётся web-only; mobile — enroll + approve (выбрано) | Не ослабляет bridge; approve-подпись secret-free (private key не покидает Rust); работает уже сейчас | Первое устройство аккаунта не может быть мобильным; mobile-first bootstrap откладывается |
| D. Dedicated opaque-secret канал post-G2 | Позволяет mobile-first позже | Новый протокол/аудит; не входит в G1/G2 |

## Решение

**Вариант C для G1/G2.**

1. **Секреты не пересекают bridge.** Passphrase, recovery phrase, private halves, backup plaintext и производные ключи не появляются ни в command payload, ни в events, ни в state. Исключение v1 `accountPassword` остаётся только для v1-восстановления до `FCS2-7a` и не расширяется на v2.
2. **Bootstrap `POST epochs` остаётся web-only** на время G1/G2. Первый v2 primary epoch для v1-аккаунта создаёт web-клиент; это фиксируется как остаточное ограничение `FCS2-5b`/`5b-evidence`, а не как скрытый обход.
3. **Mobile присоединяется к существующей v2-эпохе:** `materialEnsure` → pending §3.2 bundle → `PUT .../devices/{deviceUuid}/bundle` (pending) → активное устройство той же эпохи одобряет.
4. **Approve-подпись — native и secret-free.** Новая команда bridge подписывает точный preimage §3.4 ключами approving device, которые остаются в Rust; наружу уходят только две подписи и публичные id. Host собирает `ApproveDeviceV2RequestDto` и делает `POST .../approve`. Preimage (не менять): `flora.messaging.device-approve.v2 | userUuid | keyEpochId | newDeviceUuid | approvingDeviceUuid | newDeviceKeyId | newDeviceSigningEd25519PublicKeyBase64Url | newDeviceSigningMlDsa65PublicKeyBase64Url`; kernel-функция `build_device_approve_v2` проверяет active/epoch/self/`deviceKeyId` derivation.
5. **Account-identity import / active-bundle publish** для мобильного устройства выполняется только путями, где private halves не покидают native (backup/recovery/D2D внутри native). До реализации такого пути мобильное устройство остаётся pending; публикация active bundle и получение сообщений на него — post-G2 или отдельный ADR.
6. **Mobile-first bootstrap** (если продукт потребует) — отдельный ADR post-G2: dedicated opaque-secret канал с zeroize, запретом events/persistence, security review и отдельными векторами. Этот ADR такой канал не вводит.

## Последствия

- Bridge остаётся secret-free; approve можно реализовать аддитивно (schema v7: команда подписи + событие с двумя подписями), ABI layout не меняется.
- Mobile не может быть первым устройством аккаунта: сценарий «existing v1 account → v2 на мобильном» требует web-bootstrap. Это документированный residual, а не блокер approve/enroll-путей.
- `FCS2-5b`/`5b-evidence` должны явно перечислять это ограничение; `FCS2-7a` не удаляет web-bootstrap, пока не появится mobile-first ADR.
- Approve-подпись не требует передачи ключей: host получает только подписи; сервер проверяет их по registry-ключам активного устройства.
- Никаких новых гейтов, кроме существующих: bridge schema review, `ffi_abi` §6, security review для approve-команды.

## Пересмотр

Триггер: продукт требует mobile-first bootstrap (первое устройство аккаунта — мобильное) или появляется требование активировать mobile-only аккаунты. Тогда — новый ADR с opaque-secret каналом, zeroize и security review; до этого действует вариант C. Дата пересмотра — не позже `FCS2-G2` cutover review.
