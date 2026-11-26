# P6-2 decisions — product / wire

Решения, которые план требовал до продолжения P6-2. Формат: контекст → варианты → решение →
последствия → триггер пересмотра. Владелец — product owner; записи от 2026-11-26 сделаны
agent-ом по прямому указанию пользователя («зафиксируй решение, найди лучшее»).

## D-P6-2-1 — Stickers: нет нового wire-kind (2026-11-26)

**Статус:** accepted.

**Контекст.** `sticker` не входит в frozen v1 plaintext: hardening SoT сводит неизвестный
`kind` к `{ kind: "unknown", originalKind }` (`products/fscp/ts/src/envelope_hardening.test.ts`),
поэтому «стикер как новый блок» невозможен без изменения wire. Панели стикеров в legacy web и
mobile сейчас — emoji/text-вставка; каталога стикеров и лицензированных ассетов нет.

**Варианты.**

| Вариант | Что | Вердикт |
| --- | --- | --- |
| A. Новый `sticker` block kind | Правильная семантика, но новый plaintext kind | **Отклонён:** frozen v1; hardening даст `unknown`, старые клиенты потеряют блок |
| B. Зарезервированный MIME (`image/x-flora-sticker`) на image-блоке | Формально только `contentType`-строка, wire не меняется | **Отклонён:** wire-level конвенция без каталога и рендерера; пришлось бы расширять серверный allow-list ради семантики, которую никто не читает |
| C. Image-блок со стандартным прозрачным контейнером + клиентская подача | `image` kind уже есть; `contentType` — `image/webp` (alpha) с fallback `image/png`; клиент рисует стикер без пузыря и с продуктовым размером | **Принят** |

**Решение.** До появления каталога стикеры остаются emoji/text в композере. Когда продукт
определит каталог, стикер отправляется как обычный `image`-блок с прозрачным `image/webp`
(альтернатива `image/png`), а «стикерность» — клиентская конвенция подачи (без chrome пузыря,
bounded size). Клиенты, не знающие конвенции (legacy/native), показывают фото — деградация
безопасная. Wire, серверный MIME allow-list, контракты, БД и векторы **не меняются**.

**Последствия.**

- Residual «stickers (нет wire-kind; нужен product/wire-решение)» переклассифицирован: решение
  записано, блокер — отсутствие каталога/ассетов, а не wire. Работа переходит в P6-4/P7-4 (UI и
  каталог), а не в FSCP.
- Сервер не получает новых MIME: `image/webp`/`image/png` уже в allow-list P6-2s.
- Никакого нового `sticker`-пейлоада, `stickerId` и т.п. в v1 не появляется.

**Триггер пересмотра.** Появился продуктовый каталог стикеров/лицензирование; либо в v2
plaintext вводится отдельный kind (тогда — отдельным ADR/эрратой, не в P6-2).

## D-P6-2-2 — Bootstrap/approve: scope первого среза (2026-11-26)

**Статус:** accepted (scope decision).

**Контекст (проверено в коде).**

- Серверная часть есть и покрыта тестами: `POST .../devices/pending`, `GET .../devices`,
  `POST .../devices/{id}/approve`, `recover-key` (D2D-конверт), `unlock-complete`; DTO —
  `flora-messaging-contracts`; Rust-крипто D2D/approve — `fscp_client::device_recovery`.
- Клиентской оркестрации нет нигде: `@flora/client-core/api/messaging` содержит только
  typed-обёртки, UI approve/pending отсутствует и в legacy web, и в shell.
- Легаси-DM wire использует пользовательский device-ключ (`rootKey` = agreement, epoch identity =
  signing в bootstrap-backup), поэтому D2D-конверт может восстановить и легаси-материал; но
  устройство shell не зарегистрировано в `user_device_keys` (легаси-путь пишет только
  `/api/auth/me/e2e-public-key`), а `add_pending_device` требует существующую
  `key_epoch_public_identities`-строку. Значит approve невозможен, пока устройство-approver не
  зарегистрировано, а строка эпохи создаётся `POST epochs` или `PUT key-backup` с
  `epochIdentityPublicKeys`.
- `NoBackup`-ветка структурно не даёт epoch id (нет backup → нет `primaryKeyEpochId`), поэтому
  pending-registration в ней пока невозможна.

**Решение.** Bootstrap/approve раскладывается на срезы:

1. **P6-2t (этот срез):** I/O-free kernel `flora_client_fscp::devices` — порт
   pending/list/approve, строгий разбор `devices`, Ed25519-подпись approve по canonical
   `flora.messaging.device-approve.v1`, плюс bridge-реализация порта и URL-билдеры. Без UI и без
   изменения поведения shell.
2. **P6-2u (следующий):** регистрация устройства shell + approve-UI на уже
   зарегистрированном устройстве; prerequisite — создать `KeyEpochPublicIdentity` (heal/`PUT
   key-backup` с companion keys или `POST epochs`) и провести миграцию легаси-устройства в
   `user_device_keys`. Это отдельное решение, а не «доделка UI».
3. **P6-2v:** target-сторона — `GET recover-key`, открытие D2D-конверта, восстановление
   primary-epoch материала, unlock-complete (где FSM `recovering`) и wipe старых ключей.

**Почему не «сразу всё».** Автопубликация нового device-ключа до approve ломает расшифровку у
старого устройства; approve без зарегистрированного approver-устройства сервер отклоняет;
`NoBackup` не даёт epoch id. Любой «полный» UI без этих предусловий был бы нерабочим или
небезопасным, поэтому первый срез — проверяемое ядро, а не кнопка, которая молча не работает.

**Последствия.** Residual P6-2 сокращается до «P6-2u/P6-2v предусловия». Shell-origin wipe и
heal-upload не входят в этот срез: heal требует proven-password seam (`ensure_key_backup_on_server`
пишет только `missing`/`unreadable` при `authoritative_overwrite`, а healthy-backup — `unchanged`).

**Триггер пересмотра.** Появилось зарегистрированное устройство/эпоха у легаси-аккаунта или
решение о password-proof seam для heal.

## D-P6-2-3 — Legacy device migration: genesis-запись через `migrate-legacy` (2026-11-26)

**Статус:** accepted.

**Контекст.** Ни один клиент не регистрирует устройство в `user_device_keys`: shell публикует
один agreement-ключ в `user_e2e_keys` и получает `deviceUuid`, а строка epoch в
`key_epoch_public_identities` появляется только через `POST epochs` (FSM `locked`) или `PUT
key-backup` с companion keys. Approve требует подписи **другого active-устройства той же
epoch**, которого у legacy-аккаунта нет. Поэтому «просто добавить кнопку approve» невозможно:
на каждом аккаунте нет ни одного active-устройства.

**Варианты.**

| Вариант | Что | Вердикт |
| --- | --- | --- |
| A. `PUT key-backup` + server-side backfill | Клиент шлёт companion `epochIdentityPublicKeys`, сервер создаёт epoch и строку устройства из `user_e2e_keys`; backfill повторяется миграцией | **Отклонён как единственный путь:** требует существующего backup и не работает для shell-аккаунта без backup; backfill не может заполнить signing key, пока клиент не опубликовал identity |
| B. `POST epochs` | Новая epoch + Active-устройство в FSM `locked` | **Отклонён:** доступен только при `locked`, меняет epoch identity и семантику «отказаться от старой истории»; для обычного входа неприменим |
| C. Отдельный `POST .../devices/migrate-legacy` | Сервер переносит **существующую** legacy-привязку `(deviceUuid, agreementKey)` в реестр как genesis-устройство epoch; пишет `KeyEpochPublicIdentity` из того же запроса | **Принят** |

**Решение.** `migrate-legacy` — миграция, а не enrollment, и только для bootstrap epoch
(`00000000-0000-4000-8000-000000000001`; именованные epoch создаются `POST epochs`/
`unlock-complete`). Условия: FSM `active`/`active_new_epoch`/`recovering`/`not_initialized`
(frozen — отказ); непустой legacy `deviceUuid`; agreement-ключ запроса совпадает с сохранённым
`user_e2e_keys`-ключом после нормализации кодировки; epoch не имеет **ни одной другой** строки
`user_device_keys`. `deviceUuid` результата — legacy id; строка сразу `Active`; identity-ключ
epoch пишется из `signingPublicKeyBase64Url`, конфликт с уже сохранённым ключом — 409. Повтор
идемпотентен, `Pending` повышается до `Active`, `Revoked` отклоняется. Approve-подпись не
запрашивается.

**Почему безопасно.** Запись не создаёт новое доверие: она переносит ту привязку, которую
сервер уже использует для legacy-DM (`user_e2e_keys`), и сохраняет её `deviceUuid`. Genesis
разрешён только при пустом реестре epoch, поэтому этим путём нельзя добавить второе или
последующее устройство — для них остаются `pending` + подпись active-устройства. Уровень
доверия к JWT у миграции тот же, что у legacy `PUT /api/auth/me/e2e-public-key`: украденный
JWT уже сегодня может заменить опубликованный agreement-ключ (DoS/подмена адресации); новая
операция не даёт доступа к ciphertext, не расшифровывает backup и не выдаёт D2D-материал.

**Последствия.**

- shell при первом unlock вызывает `ensure_registered_device`: пустой список epoch → миграция;
  active-строка с теми же ключами → переиспользование; pending → ожидание approve; чужие
  устройства → `Foreign` без записи.
- Approve-UI показывает реестр; approve доступен только active-устройству и только для
  `Pending`-строки; подпись строит ядро `flora_client_fscp::devices`.
- key-backup heal, per-device ключи shell и D2D-восстановление остаются вне среза (P6-2v/P7-4);
  до них все браузеры аккаунта разделяют legacy `deviceUuid` — это соответствует legacy-модели
  «одно устройство на аккаунт».

**Триггер пересмотра.** Shell переходит на per-device ключи (тогда genesis-миграция заменяется
enrollment-ом с approve); либо появляется password-proof seam для heal/identity publication;
либо security review требует genesis-подпись (тогда — новый canonical payload и versioned
контракт, не правка текущего).

## D-P6-2-4 — Device recovery kernel: commitment, device keys, wipe (2026-11-26)

**Статус:** accepted.

**Контекст (проверено в коде).** Серверные маршруты recovery полные: `POST/GET .../devices/{id}/recover-key`,
`POST .../unlock-complete/challenge`, `POST .../unlock-complete`; D2D build/open закреплены golden-вектором;
TS `signUnlockCompletePayload` задаёт canonical-подпись. Клиентской оркестрации не было ни в
одном клиенте, и полный UI-путь упирается в три предусловия: у target-устройства есть `Pending`-строка
(значит, нужен approve на уже доверенном устройстве и UX подтверждения), для `unlock-complete` нужен
пароль, которым переупаковывается backup, а реестр устройств и epoch-материал в shell пока разделить
нельзя (один `FscpLocalMaterial`). Поэтому срез — I/O-free ядро (target и source
стороны) плюс bridge-адаптер, без UI и без включения в resolve.

**Решения.**

1. **Отдельный порт** `FscpRecoveryApi` (4 маршрута: get/post recover-key, challenge, unlock-complete),
   как и `FscpDeviceApi` в `P6-2t`: recovery не расширяет `E2eApi`/`FscpDeviceApi` для всех адаптеров
   и фейков.
2. **Recovered-эпохи входят в новый password backup со `status: recovered`**, а не `active`.
   Это единственный честный статус («восстановлена из бэкапа») и одновременно делает epoch-set
   commitment действительно другим: сервер отклоняет успешный `unlock-complete` с неизменённым
   `epochSetHash` (`409 epoch_set_hash_unchanged`). Переписывание тех же эпох как `active`
   воспроизвело бы pre-recovery hash и было бы отклонено.
3. **`newDeviceSigning/AgreementPublicKeyBase64Url` — ключи самого target-устройства**
   (его pending-регистрация), а не восстановленные epoch-root'ы. В legacy single-key модели они
   совпадают (agreement = epoch root, signing = epoch identity), в per-device модели — нет; ядро
   принимает публичные половины явно, чтобы slice per-device ключей не менял контракт.
4. **После `204` ядро перечитывает реестр** и привязывает восстановленный материал к новой
   `Active`-строке с ключами устройства: сервер выдаёт новый `deviceUuid` и не возвращает его в теле.
   Строка `Pending` при этом остаётся — поиск идёт только по `Active` с точным совпадением обоих ключей.
5. **Wipe = перезапись профиля хостом.** Ядро не владеет хранилищем (нет `KeyStorage` в recovery-портах),
   возвращает `FscpRecoveryCompleted { material, epochs, device_uuid }`; host пишет профиль поверх
   pre-recovery identity (та же модель, что у resolve/`finalize`). Складские wipe'ы сверх профиля —
   отдельный срез.
6. **Source-сторона шифрует конверт на agreement-ключ target из реестра**, никогда из аргументов
   вызова; `recovery_request_id` и соль/нонс берутся из injected `Rng`.

**Почему безопасно.** Открытие возможно только ключом target-устройства и только после проверки
source-подписи ключом из `Active`-строки реестра; envelope-поля сверяются с server-attested
ids. Подписи `unlock-complete` строятся по canonical-строке сервера, публичные ключи сверяются
с приватными (fail-closed). Пустой пароль и битые ключи устройства отклоняются до любого write.
Сервер по-прежнему не видит plaintext и не расшифровывает backup.

**Последствия.** Residual P6-2 сокращается до продуктового пути: approve/recovery UX на обоих
устройствах (уведомление, fingerprint, подтверждение), per-device ключи shell, password-proof
seam для heal, provisioning. `P6-2v` в плане закрыт как agent part.

**Триггер пересмотра.** Появился UI-поток trusted-device recovery; либо shell переходит на
per-device ключи (тогда `FscpLocalMaterial` дополняется device-ключом, а recovery возвращает оба
комплекта); либо сервер меняет `unlock-complete` (возвращает `deviceUuid`/принимает неизменённый
commitment) — тогда versioned-контракт и errata, не правка текущего.

## D-P6-2-5 — Trusted-device recovery: source-сторона и fingerprint (2026-11-26)

**Статус:** accepted (scope decision).

**Контекст (проверено в коде).** Ядро обеих половин recovery есть (`P6-2v`), но продуктовая
поверхность отсутствовала полностью: панель устройств показывала строки без отпечатка ключа и
одобряла pending одним кликом, без подтверждения; отправить recovery-конверт было нечем, хотя
`deliver_recovery_envelope` и `recovery_payload_from_local_material` готовы. Спека
(`e2e_security.md` §«Единый password reset») требует, чтобы старое устройство показало запрос с
fingerprint нового device key и получило явное подтверждение перед передачей E2E root.

**Решение.** Первый срез recovery — **source-сторона**, без новых ключей и без wire-изменений.

1. Каждая строка реестра показывает fingerprint signing-ключа устройства: первые 12
   base64url-символов, сгруппированные по четыре (`ABCD-EFGH-IJKL…`). Это локальная подсказка,
   не trust anchor: ядро по-прежнему сверяет ключи из server-реестра.
2. `Approve` и `Send recovery key` проходят через явное подтверждение с тем же fingerprint (или
   именем target-устройства); `Cancel` возвращает строку в исходное состояние. Approve больше
   не отправляется одним кликом.
3. После успешного approve панель сразу открывает подтверждение отправки recovery-конверта для
   этого устройства: target уже зарегистрирован, и это следующий шаг spec-потока.
4. Конверт строится из открытого материала (`recovery_payload_from_local_material`) и
   подписывается signing-ключом этого устройства; source device id берётся только из server-
   реестра (`device_uuid_from_server`), иначе `NotRegistered`. Действие доступно только для строк
   **bootstrap-эпохи**: shell-профиль хранит материал одной эпохи, и пометить его как named epoch
   было бы ложью.
5. Время жизни конверта показывается локальным временем (`expiresAt`), без второй копии каталога.

**Почему безопасно.** Подтверждение привязано к видимому отпечатку ключа, поэтому скрытый
approve/recovery одним кликом невозможен. Recovery-конверт уходит только на `Active`-строку,
которую сервер уже подтвердил, и шифруется на agreement-ключ из реестра, а не из аргументов;
ядро открывает его только ключом target-устройства и только после проверки source-подписи.
Панель не хранит ключи: материал дублируется на время запроса и отбрасывается. Lock/idle
сбрасывают подтверждения и состояние.

**Последствия.** Source-половина продуктового пути закрыта; `P6-2` остаётся открытым.
Target-сторона (новый браузер без материала: per-device ключи, pending-registration по epoch id
из backup-метаданных, `complete_unlock_recovery`, rebind) — следующий срез `P6-2x`; без неё
source-действие адресует устройство, которое создал другой клиент. Key-backup heal с паролем и
repeated-recovery commitment остаются отдельными решениями.

**Триггер пересмотра.** Появился target-срез per-device ключей; либо панель начинает работать с
named epoch (тогда payload строится из epoch-материала, а не из bootstrap-профиля).

## D-P6-2-6 — Target-side device identity: pending profile, device keys, approval relay (2026-11-26)

**Статус:** accepted.

**Контекст (проверено в коде).** `resolveFscpMaterialOnDevice` считал любой сохранённый профиль
epoch-материалом и сверял его с `user_e2e_keys`; устройства в реестре и approve-подпись строились
из тех же половин, что и epoch. У браузера без материала (E2E locked после reset) нет ни epoch id
(он есть только в backup-метаданных), ни ключей, которые сервер уже approved; а `approve` отдаёт
`trustedDeviceApprovalToken` старому устройству, и канала доставки его новому не существовало.

**Решения.**

1. **Pending-профиль.** Браузер без материала создаёт собственную device-пару и регистрирует её
   `pending` в epoch из `primaryKeyEpochId` backup-метаданных (`begin_pending_enrollment`). Пока
   recovery не завершён, профиль помечен `pendingDeviceEpoch`; `resolve` возвращает
   `registration_pending` и **не** сверяет идентичность с `user_e2e_keys`, поэтому pending-профиль
   не превращается в `key_mismatch` и не теряется.
2. **Device-ключи живут рядом с epoch-ключами.** `FscpProfileRecord` получает необязательные
   `deviceAgreementPrivateB64`/`deviceSigningPrivateB64`; `FscpLocalMaterial` — аксессоры
   `device_*` с legacy-fallback на epoch-половины. Реестр, approve-подпись и подпись source-конверта
   используют device-половины, сообщения и password backup — epoch-половины. Legacy-профили без
   device-ключей работают как раньше, поэтому конвертация существующих браузеров не требуется.
3. **Завершение.** `complete_pending_recovery` привязывает `unlock-complete` к pending-строке и
   pending-ключу; `adopt_recovered_material` собирает итоговый профиль: epoch-половины —
   восстановленные, device-половины — идентичность pending-устройства, маркер снят, id — новая
   Active-строка.
4. **Relay approval-токена.** `POST recover-key` принимает необязательный
   `trustedDeviceApprovalToken`; сервер проверяет binding (kind/user/TTL/epoch/target device) и
   хранит его с конвертом, `GET recover-key` возвращает токен target-у. `unlock-complete`
   дополнительно сверяет epoch токена с `keyBackup.primaryKeyEpochId` и ключи строки
   `newDeviceUuid` с `newDevice*` запроса (errata-8).
5. **Повторная отправка конверта** без токена допустима: поле остаётся `null`, и клиент обязан
   предъявить собственный proof (recovery-phrase flow); relay лишь закрывает trusted-device flow.

**Почему безопасно.** Pending-профиль не публикует ничего в `user_e2e_keys` и не получает прав:
`add_pending_device` создаёт строку `Pending`, а Active появляется только после подписи
active-устройства. Токен бесполезен без epoch-материала (его подписей требует `unlock-complete`)
и привязан к конкретной pending-строке; сервер отклоняет токен чужой epoch/устройства до записи.
Открытие конверта по-прежнему возможно только agreement-ключом target-устройства и только после
проверки source-подписи по реестру.

**Последствия.** Target-ядро и транспорт закрыты; `P6-2x` остаётся открытым по UI-половине
(панель ожидания/approve, fingerprint, ввод пароля, polling), push-уведомлению, конвертации
существующих браузеров на per-device ключи и key-backup heal с паролем — следующий срез `P6-2y`.

**Триггер пересмотра.** Shell начинает конвертировать legacy-профили в per-device ключи; либо
сервер перестаёт выдавать approval-токен в ответе `approve` (тогда relay становится
самостоятельной выдачей); либо `unlock-complete` принимает неизменённый commitment.

## D-P6-2-7 — Target-side recovery UX: explicit start, polling, password to finish (2026-11-26)

**Статус:** accepted.

**Контекст (проверено в коде).** Ядро target-стороны есть (`P6-2x`): `begin_pending_enrollment`,
`pending_enrollment_state`, `complete_pending_recovery`, `adopt_recovered_material`, а resolve
короткозамыкает pending-профиль в `registration_pending`. Продуктовой поверхности не было: shell
мапил `RegistrationPending` в терминальный `Failed`, `recovering`-состояние аккаунта
показывалось как обычное «введите пароль», а отправить target в восстановление было нечем.

**Решения.**

1. **Явный старт, не авто-enrollment.** Восстановление запускает действие «Recover this
   browser» в unlock-панели (состояния `needs-password`/`wrong-password`). Автоматическая
   регистрация `pending` для каждого браузера, который ещё не ввёл пароль, засоряла бы реестр
   и предполагала бы худшее. `recovering`-FSM показывает тот же блок без формы пароля: старый
   backup новым паролем не открывается, и только trusted-device flow может продолжить.
2. **Pending-идентичность переживает перезагрузку.** Старт регистрирует устройство и сразу
   пишет pending-профиль под cross-tab owner gate; повторный resolve возвращает
   `registration_pending`, панель возобновляет ожидание вместо повторного enrollment.
3. **Ожидание = опрос + ручная проверка.** Панель опрашивает реестр раз в 5 с (один запрос в
   полёте) и даёт кнопку «Check approval»; `Active` открывает форму, `Revoked`/`Foreign`
   останавливает опрос и предлагает начать заново. Ошибки опроса не меняют состояние: следующий
   тик повторяет.
4. **Пароль завершает восстановление.** Submit в состоянии `recovery` идёт в
   `complete_pending_recovery` (approval-токен берётся из конверта), затем `adopt_recovered_material`,
   запись профиля и обычное открытие сессии. Пустой пароль отклоняется до любых записей.
5. **Ошибки не выдают kernel-текст.** Отдельные строки только для тех исходов, которые меняют
   действие пользователя: пустой пароль, конверт ещё не доставлен (`404`), конверт непригоден
   (`MissingProof` или провал проверки); всё остальное — «recovery could not be finished».

**Почему безопасно.** Pending-строка не даёт прав до подписи active-устройства; профиль пишется
под тем же owner gate, что и resolve, поэтому гонки с wipe/resolve нет; материал не покидает
память и удаляется на lock/logout/idle; поздние ответы отбрасываются generation-счётчиком.
Панель не хранит пароль и не логирует его.

**Последствия.** Residual P6-2 сокращается до push-уведомления на старое устройство (нет
push-инфраструктуры — отложено к P6-4/P7), конвертации legacy-профилей на per-device ключи
(требует self-approve решения) и key-backup heal с паролем. Повторный recovery
уже-`recovered` epoch set остаётся продуктовым решением (`409`).

**Триггер пересмотра.** Появилась push-инфраструктура для source-устройства; либо продукт
разрешает self-approve конвертацию существующих браузеров; либо сервер начинает возвращать
`deviceUuid` из `unlock-complete` (тогда клиент перестаёт перечитывать реестр).

## D-P6-2-8 — Per-browser device identity: explicit conversion (2026-11-26)

**Статус:** accepted.

**Контекст (проверено в коде).** `user_e2e_keys` хранит одну legacy-привязку
`(deviceUuid, agreementKey)` на аккаунт, и `migrate-legacy` переносит её как genesis-устройство
(D-P6-2-3). Поэтому все браузеры legacy-аккаунта предъявляют один `deviceUuid`: реестр не
различает их, revoke одного задевает всех, а `finalize_with_server_pubkey` при каждом resolve
писал в профиль id из server-bundle и затирал собственный registry-id устройства, если он уже
был (approve и D2D-подпись восстановленного профиля после перезагрузки уходили в чужую строку).

**Решения.**

1. **Явное действие, не автомат.** Панель устройств предлагает «Use a separate key for this
   browser», пока открытый материал не несёт device-пары и его строка `Active`. Клик запускает
   конверсию; до клика в реестр ничего не пишется. Автоматическая конверсия отклонена: она
   добавляла бы вторую строку каждому аккаунту с одним браузером, а D-P6-2-7 уже зафиксировал
   явный старт как норму для записей реестра.
2. **Подпись epoch-ключом.** `convert_legacy_device_identity` генерирует свежую device-пару из
   инжектированного RNG, регистрирует её `pending` и подтверждает active-строкой epoch, ключ
   которой у браузера уже есть. Это не JWT-доверие: сервер проверяет Ed25519-подпись над
   canonical `device-approve.v1`. Новая строка даёт браузеру отдельный `deviceUuid` — адресацию
   approve/revoke/recovery.
3. **Epoch-половины не меняются.** Сообщения и password backup остаются на epoch-ключах;
   конверсия добавляет только `deviceAgreementPrivateB64`/`deviceSigningPrivateB64` и server-id
   новой строки.
4. **Server-bundle не перетирает собственный id.** `finalize_with_server_pubkey` берёт
   `deviceUuid` из bundle только для legacy-профиля (без device-пары); профиль с device-парой
   сохраняет свой registry-id. Это закрывает затирание id у восстановленных устройств при каждом
   resolve.

**Почему безопасно.** Конверсия возможна только из открытой сессии и только для профиля, чьи
ключи совпадают с `Active`-строкой; подпись проверяет сервер, pending → Active минует JWT-only
путь. Новая строка не открывает новых данных: приватный epoch-ключ у браузера уже был. Ошибка
любого шага не меняет профиль (материал пишется только после успешного approve), повторный клик
идемпотентен, `AlreadyDeviceIdentity` — no-op.

**Последствия.** Residual сужается до: genesis-строку нельзя отозвать без потери legacy-привязки
(продуктовое решение), автоматическая конверсия всех браузеров при unlock не делается,
push-уведомление старому устройству, key-backup heal и повторный recovery — P6-2z/P6-4.

**Триггер пересмотра.** Продукт решает конвертировать браузеры автоматически при unlock; либо
`migrate-legacy` перестаёт создавать genesis-строку как отдельное устройство; либо появляется
безопасный revoke genesis-строки.

## D-P6-4-1 — Share export: canvas card + download allowance (2026-11-26)

**Статус:** accepted (early P6-4 slice inside the chat route group).

**Контекст.** `P6-4` требует DOM-to-image share export 1080×1350 с p95 ≤ 300 ms и taint-тестом
(`budgets.md`). Реальная пользовательская поверхность чата — сообщение, а не пост: пост в shell
пока фикстура, у сообщения есть уже расшифрованные тексты и медиа. `P6-2q`/`P6-2s` уже отдали
коллажи и hardened media в тот же route group; share — следующий срез.

**Варианты.**

| Вариант | Что | Вердикт |
| --- | --- | --- |
| A. Снимок живого DOM (`html-to-image`/`foreignObject`) | Универсально, но тянет библиотеку или SVG-сериализацию HTML | **Отклонён:** новая зависимость, sanitizer/taint-риск, HTML без надобности |
| B. Canvas-карточка из примитивов | Текст через `fillText`, фото из расшифрованных `Blob`, геометрия в host-тестируемом модуле | **Принят** |
| C. Серверный рендер | Не зависит от браузера | **Отклонён:** plaintext-медиа и текст не должны уходить на сервер |

**Решение.** Кнопка `Share` на каждом читаемом сообщении отрисовывает карточку 1080×1350:
вордмарк, отправитель и дата, текст (word-wrap, до 14 строк, `…` при обрезке), до 4 фото
(cover-crop, подгрузка ciphertext'а через bridge только если фото ещё не открыто), строки
voice/video с длительностью, футер. Цвета и шрифт читаются из живых CSS-токенов
(`--flora-bg`, `--flora-white-template`, `--flora-text-secondary`, `--flora-accent`,
`--flora-accent-dark`, `font-family` body), hex в компоненте не хардкодится. Текст рисуется
только `fillText`, поэтому разметка в сообщении остаётся данными; после последнего draw
выполняется `getImageData(0,0,1,1)` — runtime taint-check. Заблокированные (`locked`)
сообщения кнопку не получают. Экспорт один в полёте, сбрасывается на смену чата, idle-lock,
lock и logout; поздний результат отбрасывается generation-счётчиком, временные blob URL
отзываются после отрисовки.

**Почему download, а не preview.** Файл переупаковывается в `application/octet-stream` перед
`URL.createObjectURL`: Firefox иначе проверяет `image/png` blob как навигацию и применяет
`frame-src`. Поэтому sandbox iframe получает `allow-downloads`, а top-level opener — `blob:` в
`frame-src` (Firefox проверяет download вложенного sandboxed iframe по CSP родителя); записано
в [`csp.md`](../security/csp.md). Chrome и WebKit скачивают blob и без этой пары, но одна
матрица проще двух путей.

**Последствия.** Wire/contracts/БД/i18n-ключи только аддитивно (5 ключей); новых крейтов и
зависимостей нет; серверный рендер отсутствует. Замер: p95 16/9/34 ms (Chromium/Firefox/WebKit)
при бюджете 300 ms; PNG 1080×1350, фото-карточка тянет asset только при экспорте. Остаются:
стикеры, коллажи сверх 4, voice/video-коллажи, signed URL plaintext-медиа и share постов
(нужны реальные данные ленты).

**Триггер пересмотра.** Появился реальный post surface (share поста), либо продукт требует
другой формат/композицию карточки; либо браузерная матрица разрешает download без `blob:` в
`frame-src` (тогда CSP-послабление снимается).
