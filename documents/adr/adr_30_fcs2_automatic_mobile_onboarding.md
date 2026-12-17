# ADR-30 — FCS-2 automatic mobile onboarding: mobile-first bootstrap, auto-approve по step-up consent, first-contact без баннера

- Статус: `accepted` (2026-12-17; user directive «максимум автоматики», вариант A)
- Дата: 2026-12-17
- Владелец: архитектор экосистемы + владелец безопасности + product owner
- Связанные разделы: [`fscp_v2.md`](../security/fscp_v2.md) §3.4/§3.5/§3.6/§6.4/§6.5/§7/§10.1/§10.4/§17; [`ffi_abi.md`](../security/ffi_abi.md) §2.1/§2.3/§2.4/§6; [`e2e_security.md`](../security/e2e_security.md) §Backup passphrase/§Devices/§Подлинность ключей; [`adr_27_fcs2_mobile_bootstrap_secret_boundary.md`](adr_27_fcs2_mobile_bootstrap_secret_boundary.md); [`fcs2_decision_record.md`](../plan/fcs2_decision_record.md) D29/D30/D40/D54
- Supersedes: ADR-27 в части «bootstrap остаётся web-only» (вариант C, §Решение п.2/п.6). Секретная граница `ffi_abi.md` §6 сохраняется: passphrase/private halves/derived keys не пересекают bridge.
- Не меняет: wire-формат FCS-2 и wire-байты, существующие имена HTTP DTO и маршрутов, номера D-решений, ABI layout/версию конверта, обязательность approve-подписи и crypto-проверок D30. Миграции wire нет: только additive route/DTO поле (`autoApproveDeviceUuids`), additive routes (`auto-approve-consent`, `pending-devices`) и additive bridge v10 команда `fscp.v2.bootstrapEpoch` + host transport operation `postEpochs`.

## Контекст

Product owner принял решение «максимум автоматики» (вариант A): mobile должен быть самостоятельным клиентом, а безопасность должна работать автоматически и не мешать пользователю. Текущие ограничения мешают этому:

- ADR-27 (вариант C) запрещает mobile-first bootstrap: `POST epochs` создаёт только web, passphrase и account-identity private halves не пересекают bridge (`ffi_abi.md` §6).
- `fscp_v2.md` §3.4/§10.4 запрещают auto-approve: source показывает fingerprint и требует явное подтверждение пользователя; auto-approve запрещён (D30).
- `fscp_v2.md` §6.4/§7/D54 требуют key-change warning на first-contact TOFU; mobile/web показывают баннер «Ключ шифрования E2E … получен впервые…» на каждый первый контакт (и повторно после рестарта из-за process-local anchors).

Инварианты, которые сохраняются:

- приватные ключи, passphrase, backup plaintext и производные ключи не пересекают bridge ни в каком направлении (`ffi_abi.md` §6);
- approve-подпись активного устройства и проверка target bundle/approve-подписи source обязательны (D30 в части криптографической проверки не ослабляется);
- rebind (изменение account identity keys) остаётся громким key-change warning и не отключается;
- account password и Auth password hash не открывают backup (D40).

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Максимум автоматики (выбрано): native mobile bootstrap + auto-approve с fresh step-up consent + silent first-contact TOFU | Mobile самостоятелен; меньше трения; security-проверки и rebind warning сохранены | Новая bridge v10 команда требует security review и тестов на непересечение секретов; consent endpoint и TTL 300 с нужно реализовать и покрыть негативами |
| B. Status quo (ADR-27 C + ручное подтверждение + first-contact баннер) | Не меняет модель угроз | Mobile не может быть первым устройством; пользователь постоянно подтверждает устройства и видит баннеры |
| C. Полный auto-approve без consent и отключение first-contact/rebind warning | Максимальная автоматика | Ослабляет D30/D54; активный сервер/перехват может провести устройство без свежей аутентификации; отклонено |

## Решение

**Вариант A.**

1. **Mobile-first bootstrap.** Mobile получает право создавать первую v2 primary epoch автоматически для аккаунта в состоянии `not_initialized`, а также для legacy-аккаунтов без v2 primary epoch (то же bootstrap-условие отсутствия v2 epoch; серверные state guards §3.5/§3.6 и step-up D29 для `active` сохраняются). Новая FFI-команда bridge v10 `fscp.v2.bootstrapEpoch` вызывает kernel `bootstrap_epoch_v2` напрямую в native-store. Passphrase генерируется внутри Rust из OS CSPRNG и **не пересекает bridge** (ни в command, ни в events/state); salt, nonce, root key и identity keys генерируются там же. В JS уходят только публичные ids и sealed POST body через host transport operation `postEpochs` (закрытая таблица операций, без URL и токенов). Web bootstrap остаётся альтернативным путём. ADR-27 в части «bootstrap остаётся web-only» считается superseded этим ADR; секретная граница §6 `ffi_abi.md` сохраняется: passphrase/private halves/derived keys не пересекают bridge.
2. **Автоматический approve + D2D (auto-approve).** Активное устройство (web или mobile) автоматически, без fingerprint-подтверждения пользователем, подписывает approve и отправляет D2D recovery envelope новому pending-устройству того же аккаунта (той же epoch), если новое устройство подтвердило свежую аутентификацию: `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent` с `stepUpToken` (существующий `/api/auth/step-up`, D29, TTL 300 с). Consent привязан к `(userUuid, keyEpochId, deviceUuid)` и действует 300 с. `GET /api/messaging/e2e/epochs/{keyEpochId}/pending-devices` возвращает `autoApproveDeviceUuids` — только для устройств с действующим consent; активное устройство авто-одобряет только их. Это заменяет требование «source показывает target fingerprint и требует явное подтверждение пользователя» для consent-eligible устройств; для остальных pending-устройств ручное подтверждение остаётся. Approve-подпись и проверка target bundle/approve-подписи source остаются обязательными (D30 в части криптографической проверки не ослабляется). Auto-approve без действующего fresh step-up consent запрещён.
3. **Первый контакт без баннера.** First-contact TOFU (`firstContact` verdict) по-прежнему выполняется: bundle проверяется по account-identity-signed bundle. Якорь `(senderUserUuid, keyEpochId)` фиксируется автоматически без пользовательского баннера/key-change warning. Громкое предупреждение об изменении ключа (`rebind`) остаётся обязательным и не отключается. Для mobile durable-якоря — отдельный инженерный срез (сейчас process-local); это не меняет wire.
4. **Границы и совместимость.** Wire-байты FCS-2, существующие имена HTTP DTO/маршрутов и номера D-решений не меняются; миграции wire нет. Изменения только additive: bridge v10 команда `fscp.v2.bootstrapEpoch` и host transport operation `postEpochs`, HTTP route `auto-approve-consent` и `pending-devices`, DTO поле `autoApproveDeviceUuids`. D30/D40/D54 сохраняют номера; их нормативные формулировки в `fscp_v2.md`/`e2e_security.md` уточняются без ослабления криптографических проверок.

## Последствия

- `fscp_v2.md` обновляется точечно: §3.4/§10.4 (исключение auto-approve при действующем consent), §6.4/§6.5/§7/D54 (first-contact anchor без UI-баннера, rebind warning сохраняется), §3.5/§3.6/§10.1/D40 (passphrase может генерироваться на устройстве из OS CSPRNG и храниться в native secure storage; на сервер/Auth/логи не попадает; account password backup не открывает), §17 (negative auto-approve без consent запрещён).
- `e2e_security.md` обновляется в §Backup passphrase, §Devices и §Подлинность ключей.
- Следующий срез: `ffi_abi.md` §2.1/§2.3/§2.4/§6 должен получить additive bridge v10 — команда `fscp.v2.bootstrapEpoch`, операция `postEpochs`; секретная граница §6 не меняется. Для команды обязательны security review, zeroize и тесты, что passphrase/private halves/derived keys не появляются в command/events/state.
- Consent endpoint и `pending-devices` требуют реализации на сервере и негативных тестов: отсутствующий/истёкший step-up, consent другого device/epoch/user, consent вне TTL 300 с, auto-approve без consent, approve-подпись/проверка target bundle не обходятся.
- Mobile получает самостоятельный первый запуск; web-bootstrap остаётся альтернативой. Durable-якоря identity для mobile — отдельный инженерный срез; до него anchors process-local и повторный first-contact после рестарта не показывает баннер (политика ADR-30), но rebind всегда громкий.
- Новые гейты не вводятся сверх существующих: bridge schema review, `ffi_abi.md` §6, security review для bridge v10/consent flow, vector/negative coverage в §17.

## Пересмотр

Триггер: продукт потребует auto-approve без fresh step-up consent, consent на устройство вне одного аккаунта/epoch, отключение rebind warning или изменение wire/HTTP DTO; также по итогам `FCS2-G2` cutover review. До этого действует вариант A. Дата пересмотра — не позже `FCS2-G2` cutover review.
